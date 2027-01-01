#!/usr/bin/env bash
# Sign a macOS .app bundle inside-out, rebuild a verified UDZO .dmg via hdiutil,
# sign the .dmg, optionally notarize + staple (when Apple Developer credentials
# are configured), and synchronize update-manifest.json checksums.
set -euo pipefail

usage() {
  cat <<'EOF'
Usage: sign-macos-bundle.sh --out-dir <dir> [--identity <id>] [--keychain <path>] [--volume-name <name>]

Environment variables (optional notarization — used only when a non-ad-hoc identity is active):
  APPLE_ID            Apple ID email for xcrun notarytool
  APPLE_TEAM_ID       10-character Apple Developer Team ID
  APPLE_APP_PASSWORD  App-specific password for xcrun notarytool
EOF
}

OUT_DIR=""
IDENTITY="-"
KEYCHAIN=""
VOLUME_NAME=""

while [ "$#" -gt 0 ]; do
  case "$1" in
    --out-dir)
      OUT_DIR="${2:-}"
      shift 2
      ;;
    --identity)
      IDENTITY="${2:-}"
      shift 2
      ;;
    --keychain)
      KEYCHAIN="${2:-}"
      shift 2
      ;;
    --volume-name)
      VOLUME_NAME="${2:-}"
      shift 2
      ;;
    -h|--help)
      usage
      exit 0
      ;;
    *)
      echo "Unknown argument: $1" >&2
      usage >&2
      exit 1
      ;;
  esac
done

if [ -z "$OUT_DIR" ]; then
  echo "::error::--out-dir is required" >&2
  exit 1
fi

if [ -z "$IDENTITY" ]; then
  IDENTITY="-"
fi

shopt -s nullglob
APPS=( "$OUT_DIR"/macos/*.app )
if [ "${#APPS[@]}" -eq 0 ]; then
  echo "::error::No .app bundle found under ${OUT_DIR}/macos" >&2
  exit 1
fi
APP_PATH="${APPS[0]}"
APP_NAME="$(basename "$APP_PATH")"

DMGS=( "$OUT_DIR"/dmg/*.dmg )
if [ "${#DMGS[@]}" -eq 0 ]; then
  echo "::error::No .dmg artifact found under ${OUT_DIR}/dmg" >&2
  exit 1
fi
DMG_PATH="${DMGS[0]}"

if [ -z "$VOLUME_NAME" ]; then
  VOLUME_NAME="${APP_NAME%.app}"
fi

IS_ADHOC=0
if [ "$IDENTITY" = "-" ]; then
  IS_ADHOC=1
fi

codesign_run() {
  local target="$1"
  shift
  local args=(--force --sign "$IDENTITY")
  if [ "$IS_ADHOC" -eq 0 ] && [ -n "$KEYCHAIN" ]; then
    args+=(--keychain "$KEYCHAIN")
  fi
  args+=("$@" "$target")

  local attempt=1
  local max_attempts=3
  while true; do
    if codesign "${args[@]}"; then
      return 0
    fi
    if [ "$attempt" -ge "$max_attempts" ]; then
      echo "::error::codesign failed after ${max_attempts} attempts for ${target}" >&2
      return 1
    fi
    echo "codesign attempt ${attempt} failed for ${target}; retrying in 3s..." >&2
    sleep 3
    attempt=$((attempt + 1))
  done
}

# Remove any Finder/AppleDouble junk or stale quarantine attributes before signing.
find "$APP_PATH" -name '.DS_Store' -delete
xattr -cr "$APP_PATH" 2>/dev/null || true

echo "=== Signing ${APP_PATH} (identity: ${IDENTITY}) ==="

# Determine main bundle executable so we sign nested Mach-Os first and the outer .app last.
MAIN_EXEC_NAME="$(/usr/libexec/PlistBuddy -c 'Print :CFBundleExecutable' "${APP_PATH}/Contents/Info.plist" 2>/dev/null || true)"
MAIN_EXEC_PATH=""
if [ -n "$MAIN_EXEC_NAME" ]; then
  MAIN_EXEC_PATH="${APP_PATH}/Contents/MacOS/${MAIN_EXEC_NAME}"
fi

if [ "$IS_ADHOC" -eq 1 ]; then
  # Valid ad-hoc signing fallback (e.g. PRs / forks without APPLE_CERTIFICATE).
  codesign_run "$APP_PATH" --deep
else
  # 1. Sign all nested Mach-O binaries (helpers like Contents/Resources/bin/rg, dylibs, frameworks' binaries) deepest-first.
  NESTED_BINS=()
  while IFS= read -r -d '' candidate; do
    if [ -n "$MAIN_EXEC_PATH" ] && [ "$candidate" = "$MAIN_EXEC_PATH" ]; then
      continue
    fi
    if [[ "$(file -b "$candidate")" == *"Mach-O"* ]]; then
      NESTED_BINS+=("$candidate")
    fi
  done < <(find "$APP_PATH/Contents" -type f ! -path '*/_CodeSignature/*' -print0)

  if [ "${#NESTED_BINS[@]}" -gt 0 ]; then
    while IFS= read -r bin_path; do
      [ -n "$bin_path" ] || continue
      echo "Signing nested Mach-O: ${bin_path}"
      codesign_run "$bin_path" --options runtime --timestamp
    done < <(printf '%s\n' "${NESTED_BINS[@]}" | awk -F/ '{ print NF "\t" $0 }' | sort -rn | cut -f2-)
  fi

  # 2. Sign any nested bundles (.framework, .xpc, .appex, .app) deepest-first.
  NESTED_BUNDLES=()
  while IFS= read -r -d '' bundle_dir; do
    NESTED_BUNDLES+=("$bundle_dir")
  done < <(find "$APP_PATH/Contents" -type d \( -name '*.framework' -o -name '*.xpc' -o -name '*.appex' -o -name '*.app' \) -print0)

  if [ "${#NESTED_BUNDLES[@]}" -gt 0 ]; then
    while IFS= read -r bundle_path; do
      [ -n "$bundle_path" ] || continue
      echo "Signing nested bundle: ${bundle_path}"
      codesign_run "$bundle_path" --options runtime --timestamp
    done < <(printf '%s\n' "${NESTED_BUNDLES[@]}" | awk -F/ '{ print NF "\t" $0 }' | sort -rn | cut -f2-)
  fi

  # 3. Sign the outer .app bundle (signs main executable, binds Info.plist, seals Resources).
  echo "Signing outer app bundle: ${APP_PATH}"
  codesign_run "$APP_PATH" --options runtime --timestamp
fi

echo "=== Verifying ${APP_PATH} ==="
codesign --verify --deep --strict --verbose=4 "$APP_PATH"
codesign -dvvv "$APP_PATH" 2>&1

echo "=== Rebuilding mountable UDZO .dmg via hdiutil ==="
# draki-bundler's pure-Rust UDIF writer emits disk images that macOS hdiutil rejects
# with Error -192; rebuild the DMG natively with hdiutil from the signed .app bundle.
DMG_STAGE="$(mktemp -d "${TMPDIR:-/tmp}/spark-dmg-stage.XXXXXX")"
trap 'rm -rf "$DMG_STAGE"' EXIT

ditto "$APP_PATH" "${DMG_STAGE}/${APP_NAME}"
ln -s /Applications "${DMG_STAGE}/Applications"

# Remove stale pre-repack DMG and stale blockmap.
rm -f "$DMG_PATH" "${DMG_PATH}.blockmap"

hdiutil_attempt=1
while true; do
  if hdiutil create \
    -volname "$VOLUME_NAME" \
    -srcfolder "$DMG_STAGE" \
    -ov \
    -format UDZO \
    "$DMG_PATH"; then
    break
  fi
  if [ "$hdiutil_attempt" -ge 3 ]; then
    echo "::error::hdiutil create failed after 3 attempts" >&2
    exit 1
  fi
  echo "hdiutil create attempt ${hdiutil_attempt} failed (transient busy); retrying in 3s..." >&2
  sleep 3
  hdiutil_attempt=$((hdiutil_attempt + 1))
done

hdiutil verify "$DMG_PATH"

echo "=== Signing ${DMG_PATH} ==="
if [ "$IS_ADHOC" -eq 1 ]; then
  codesign_run "$DMG_PATH"
else
  codesign_run "$DMG_PATH" --timestamp
fi

echo "=== Verifying ${DMG_PATH} ==="
codesign --verify --deep --strict --verbose=4 "$DMG_PATH"
codesign -dvvv "$DMG_PATH" 2>&1

# Optional Apple notarization & stapling when Developer ID credentials are configured.
NOTARIZED=0
if [ "$IS_ADHOC" -eq 0 ] && [ -n "${APPLE_ID:-}" ] && [ -n "${APPLE_TEAM_ID:-}" ] && [ -n "${APPLE_APP_PASSWORD:-}" ]; then
  echo "=== Submitting ${DMG_PATH} for Apple notarization ==="
  xcrun notarytool submit "$DMG_PATH" \
    --apple-id "$APPLE_ID" \
    --team-id "$APPLE_TEAM_ID" \
    --password "$APPLE_APP_PASSWORD" \
    --wait

  echo "=== Stapling notarization ticket ==="
  xcrun stapler staple "$DMG_PATH"
  xcrun stapler validate "$DMG_PATH"
  xcrun stapler staple "$APP_PATH"
  xcrun stapler validate "$APP_PATH"
  NOTARIZED=1
else
  echo "Notarization skipped (APPLE_ID / APPLE_TEAM_ID / APPLE_APP_PASSWORD not all set, or ad-hoc signing)."
fi

echo "=== Gatekeeper assessment (spctl) ==="
if [ "$NOTARIZED" -eq 1 ]; then
  spctl --assess --type execute --verbose=4 "$APP_PATH"
  spctl --assess --type open --context context:primary-signature --verbose=4 "$DMG_PATH"
else
  spctl --assess --type execute --verbose=4 "$APP_PATH" 2>&1 || true
  spctl --assess --type open --context context:primary-signature --verbose=4 "$DMG_PATH" 2>&1 || true
fi

# Synchronize update-manifest.json with the signed/repacked .dmg and .app digests.
MANIFEST_PATH="${OUT_DIR}/update-manifest.json"
if [ -f "$MANIFEST_PATH" ]; then
  echo "=== Updating ${MANIFEST_PATH} digests ==="
  python3 - "$MANIFEST_PATH" "$APP_PATH" "$DMG_PATH" <<'PYEOF'
import hashlib
import json
import os
import sys
from pathlib import Path

manifest_path = Path(sys.argv[1])
app_path = Path(sys.argv[2])
dmg_path = Path(sys.argv[3])


def sha256_file(path: Path) -> tuple[str, int]:
    h = hashlib.sha256()
    total = 0
    with path.open("rb") as f:
        while True:
            chunk = f.read(64 * 1024)
            if not chunk:
                break
            h.update(chunk)
            total += len(chunk)
    return h.hexdigest(), total


def sha256_directory(root: Path) -> tuple[str, int]:
    entries = []

    def collect(current: Path) -> None:
        children = sorted(current.iterdir(), key=lambda p: p.name)
        for child in children:
            rel = child.relative_to(root).as_posix()
            if child.is_symlink():
                target = os.readlink(child).encode("utf-8", errors="surrogateescape")
                entries.append(("link", rel, target))
            elif child.is_dir():
                collect(child)
            elif child.is_file():
                entries.append(("file", rel, child))

    collect(root)
    h = hashlib.sha256()
    total = 0
    for kind, rel, payload in entries:
        h.update(rel.encode("utf-8"))
        h.update(b"\x00")
        if kind == "file":
            file_len = payload.lstat().st_size
            h.update(b"file\x00")
            h.update(int(file_len).to_bytes(8, "little"))
            with payload.open("rb") as f:
                while True:
                    chunk = f.read(64 * 1024)
                    if not chunk:
                        break
                    h.update(chunk)
                    total += len(chunk)
        else:
            h.update(b"link\x00")
            h.update(payload)
            total += len(payload)
    return h.hexdigest(), total


data = json.loads(manifest_path.read_text(encoding="utf-8"))
dmg_sha, dmg_size = sha256_file(dmg_path)
app_sha, app_size = sha256_directory(app_path)

for artifact in data.get("artifacts", []):
    fmt = artifact.get("format")
    if fmt == "dmg" and artifact.get("fileName") == dmg_path.name:
        artifact["sha256"] = dmg_sha
        artifact["size"] = dmg_size
        artifact.pop("blockmapFile", None)
        artifact.pop("blockmapSha256", None)
    elif fmt == "app" and artifact.get("fileName") == app_path.name:
        artifact["sha256"] = app_sha
        artifact["size"] = app_size

for plat_entry in data.get("platforms", {}).values():
    if plat_entry.get("url", "").endswith(dmg_path.name):
        plat_entry["sha256"] = dmg_sha
        plat_entry["size"] = dmg_size
        plat_entry.pop("blockmap_url", None)
        plat_entry.pop("blockmap_sha256", None)

manifest_path.write_text(json.dumps(data, indent=2) + "\n", encoding="utf-8")
print(f"Updated manifest: dmg sha256={dmg_sha} size={dmg_size}, app sha256={app_sha} size={app_size}")
PYEOF
fi
