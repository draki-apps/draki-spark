#!/usr/bin/env bash
# Sign a macOS .app bundle inside-out, rebuild a verified UDZO .dmg via hdiutil,
# sign the .dmg, optionally notarize + staple (when Apple Developer credentials
# are configured), emit a signed deterministic rsyncable .app.tar.gz + fresh
# post-sign .blockmap + .sha256, and synchronize update-manifest.json.
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

usage() {
  cat <<'EOF'
Usage: sign-macos-bundle.sh --out-dir <dir> [--identity <id>] [--keychain <path>] [--volume-name <name>] [--platform <macos-arch>]

Environment variables (optional notarization — used only when a non-ad-hoc identity is active):
  APPLE_ID                   Apple ID email for xcrun notarytool
  APPLE_TEAM_ID              10-character Apple Developer Team ID
  APPLE_APP_PASSWORD         App-specific password for xcrun notarytool
  DRAKI_SIGNING_PRIVATE_KEY  Optional Ed25519 private key to re-sign update-manifest.json
EOF
}

OUT_DIR=""
IDENTITY="-"
KEYCHAIN=""
VOLUME_NAME=""
PLATFORM=""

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
    --platform)
      PLATFORM="${2:-}"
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

if [ -z "$PLATFORM" ]; then
  case "$(uname -m)" in
    arm64|aarch64) PLATFORM="macos-aarch64" ;;
    x86_64) PLATFORM="macos-x86_64" ;;
    *) PLATFORM="macos-aarch64" ;;
  esac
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

write_sha256_sidecar() {
  local file_path="$1"
  local dir_name base_name
  dir_name="$(dirname "$file_path")"
  base_name="$(basename "$file_path")"
  if command -v sha256sum >/dev/null 2>&1; then
    (cd "$dir_name" && sha256sum "$base_name" > "${base_name}.sha256")
  else
    (cd "$dir_name" && shasum -a 256 "$base_name" > "${base_name}.sha256")
  fi
}

# Remove any Finder/AppleDouble junk or stale quarantine attributes before signing.
find "$APP_PATH" \( -name '.DS_Store' -o -name '._*' \) -delete
xattr -cr "$APP_PATH" 2>/dev/null || true

echo "=== Signing ${APP_PATH} (identity: ${IDENTITY}) ==="

MAIN_EXEC_NAME="$(/usr/libexec/PlistBuddy -c 'Print :CFBundleExecutable' "${APP_PATH}/Contents/Info.plist" 2>/dev/null || true)"
MAIN_EXEC_PATH=""
if [ -n "$MAIN_EXEC_NAME" ]; then
  MAIN_EXEC_PATH="${APP_PATH}/Contents/MacOS/${MAIN_EXEC_NAME}"
fi

if [ "$IS_ADHOC" -eq 1 ]; then
  codesign_run "$APP_PATH" --deep
else
  # 1. Sign nested Mach-O binaries deepest-first.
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

  # 2. Sign nested bundles (.framework, .xpc, .appex, .app) deepest-first.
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

  # 3. Sign outer .app bundle last.
  echo "Signing outer app bundle: ${APP_PATH}"
  codesign_run "$APP_PATH" --options runtime --timestamp
fi

echo "=== Verifying ${APP_PATH} ==="
codesign --verify --deep --strict --verbose=4 "$APP_PATH"
codesign -dvvv "$APP_PATH" 2>&1

echo "=== Rebuilding mountable UDZO .dmg via hdiutil ==="
DMG_STAGE="$(mktemp -d "${TMPDIR:-/tmp}/spark-dmg-stage.XXXXXX")"
trap 'rm -rf "$DMG_STAGE"' EXIT

ditto "$APP_PATH" "${DMG_STAGE}/${APP_NAME}"
ln -s /Applications "${DMG_STAGE}/Applications"

# Remove stale pre-repack DMG and stale DMG blockmap.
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

# Pack signed (and optionally stapled) Spark.app into a deterministic, static-first,
# rsyncable .app.tar.gz and emit a fresh post-signing .blockmap + .sha256.
APP_TARGZ="${OUT_DIR}/macos/spark-${PLATFORM}.app.tar.gz"
APP_BLOCKMAP="${APP_TARGZ}.blockmap"
rm -f "$APP_TARGZ" "$APP_BLOCKMAP" "${APP_TARGZ}.sha256" "${APP_BLOCKMAP}.sha256"

echo "=== Packing signed rsyncable ${APP_TARGZ} + ${APP_BLOCKMAP} ==="
if command -v blockmap-gen >/dev/null 2>&1; then
  blockmap-gen pack-targz --changing-last --dir "$APP_PATH" --output "$APP_TARGZ"
  blockmap-gen generate --input "$APP_TARGZ" --output "$APP_BLOCKMAP"
else
  python3 "${SCRIPT_DIR}/pack_macos_updater.py" pack \
    --app "$APP_PATH" \
    --output "$APP_TARGZ" \
    --blockmap "$APP_BLOCKMAP"
fi

write_sha256_sidecar "$APP_TARGZ"
write_sha256_sidecar "$APP_BLOCKMAP"

MANIFEST_PATH="${OUT_DIR}/update-manifest.json"
if [ -f "$MANIFEST_PATH" ]; then
  echo "=== Synchronizing ${MANIFEST_PATH} with signed ${APP_TARGZ} ==="
  python3 "${SCRIPT_DIR}/pack_macos_updater.py" sync-manifest \
    --manifest "$MANIFEST_PATH" \
    --app "$APP_PATH" \
    --dmg "$DMG_PATH" \
    --targz "$APP_TARGZ" \
    --blockmap "$APP_BLOCKMAP" \
    --platform "$PLATFORM"
fi
