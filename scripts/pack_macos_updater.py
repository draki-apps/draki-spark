#!/usr/bin/env python3
"""Deterministic static-first rsyncable macOS .app.tar.gz packer, FastCDC v2
blockmap fallback generator, and update-manifest.json synchronizer."""

from __future__ import annotations

import argparse
import base64
import gzip
import hashlib
import io
import json
import os
import shutil
import struct
import subprocess
import tarfile
import tempfile
import zlib
from pathlib import Path

MASK64 = (1 << 64) - 1
ED25519_PKCS8_PREFIX = bytes.fromhex("302e020100300506032b657004220420")


def build_gear_table(seed: int) -> list[int]:
    table: list[int] = []
    state = seed & MASK64
    for _ in range(256):
        state = (state + 0x9E3779B97F4A7C15) & MASK64
        z = ((state ^ (state >> 30)) * 0xBF58476D1CE4E5B9) & MASK64
        z = ((z ^ (z >> 27)) * 0x94D049BB133111EB) & MASK64
        table.append((z ^ (z >> 31)) & MASK64)
    return table


RSYNC_GEAR = build_gear_table(0x5253594E4341424C)
CDC_GEAR = build_gear_table(0x5550444154455231)


def is_macos_junk(name: str) -> bool:
    return name == ".DS_Store" or name.startswith("._")


def static_first_rank(rel_inside_app: str) -> tuple[int, str]:
    parts = rel_inside_app.split("/")
    if len(parts) >= 2 and parts[0] == "Contents":
        sec = parts[1]
        if sec in {"Resources", "Frameworks", "PlugIns", "Library"}:
            return (0, rel_inside_app)
        if sec in {"Info.plist", "PkgInfo"}:
            return (2, rel_inside_app)
        if sec == "MacOS":
            return (3, rel_inside_app)
        if sec == "_CodeSignature":
            return (4, rel_inside_app)
    return (1, rel_inside_app)


def collect_app_entries(app_path: Path) -> list[tuple[str, Path, str]]:
    entries: list[tuple[str, Path, str]] = []

    def walk(current: Path) -> int:
        added = 0
        for child in sorted(current.iterdir(), key=lambda p: p.name):
            if is_macos_junk(child.name):
                continue
            rel = child.relative_to(app_path).as_posix()
            if child.is_symlink():
                entries.append((rel, child, "symlink"))
                added += 1
            elif child.is_dir():
                if walk(child) == 0:
                    entries.append((rel, child, "dir"))
                added += 1
            elif child.is_file():
                entries.append((rel, child, "file"))
                added += 1
        return added

    walk(app_path)
    entries.sort(key=lambda item: static_first_rank(item[0]))
    return entries


def build_deterministic_tar_bytes(app_path: Path) -> bytes:
    buf = io.BytesIO()
    seen_inodes: dict[tuple[int, int], str] = {}
    with tarfile.open(fileobj=buf, mode="w", format=tarfile.GNU_FORMAT) as tf:
        for rel, full_path, kind in collect_app_entries(app_path):
            arcname = f"{app_path.name}/{rel}"
            st = full_path.lstat()
            info = tarfile.TarInfo(name=arcname)
            info.mtime = info.uid = info.gid = 0
            info.uname = info.gname = ""
            if kind == "dir":
                info.type, info.mode, info.size = (
                    tarfile.DIRTYPE,
                    st.st_mode & 0o7777,
                    0,
                )
                tf.addfile(info)
            elif kind == "symlink":
                info.type, info.mode, info.size = tarfile.SYMTYPE, 0o777, 0
                info.linkname = os.readlink(full_path)
                tf.addfile(info)
            else:
                inode_key = (st.st_dev, st.st_ino)
                if st.st_nlink > 1 and inode_key in seen_inodes:
                    info.type, info.mode, info.size = (
                        tarfile.LNKTYPE,
                        st.st_mode & 0o7777,
                        0,
                    )
                    info.linkname = seen_inodes[inode_key]
                    tf.addfile(info)
                    continue
                if st.st_nlink > 1:
                    seen_inodes[inode_key] = arcname
                info.type, info.mode, info.size = (
                    tarfile.REGTYPE,
                    st.st_mode & 0o7777,
                    st.st_size,
                )
                with full_path.open("rb") as src:
                    tf.addfile(info, src)
    return buf.getvalue()


def rsyncable_gzip_bytes(raw: bytes) -> bytes:
    min_w, avg_w, max_w = 4096, 8192, 32768
    mask_strict, mask_relaxed = ((1 << 14) - 1) << 50, ((1 << 12) - 1) << 52
    out = io.BytesIO()
    out.write(bytes([0x1F, 0x8B, 0x08, 0x00, 0, 0, 0, 0, 0x02, 0x03]))
    pos, total = 0, len(raw)
    while pos < total:
        if total - pos <= min_w:
            seg, pos = raw[pos:], total
        else:
            limit, fp, cut = min(total, pos + max_w), 0, min(total, pos + max_w)
            for idx in range(pos + min_w - 64, limit):
                fp = ((fp << 1) + RSYNC_GEAR[raw[idx]]) & MASK64
                seg_len = idx - pos + 1
                if (
                    seg_len >= min_w
                    and (fp & (mask_strict if seg_len < avg_w else mask_relaxed)) == 0
                ):
                    cut = idx + 1
                    break
            seg, pos = raw[pos:cut], cut
        comp = zlib.compressobj(level=9, method=zlib.DEFLATED, wbits=-15)
        out.write(comp.compress(seg))
        out.write(comp.flush(zlib.Z_FINISH if pos >= total else zlib.Z_SYNC_FLUSH))
    out.write(struct.pack("<II", zlib.crc32(raw) & 0xFFFFFFFF, total & 0xFFFFFFFF))
    return out.getvalue()


def generate_fastcdc_blockmap_gzip(data: bytes) -> bytes:
    min_s, avg_s, max_s = 16384, 65536, 262144
    mask_strict, mask_relaxed = ((1 << 17) - 1) << 47, ((1 << 15) - 1) << 49
    sizes: list[int] = []
    checksums: list[str] = []
    pos, total = 0, len(data)
    while pos < total:
        rem = total - pos
        if rem <= min_s:
            clen = rem
        else:
            max_l = min(rem, max_s)
            norm_l = min(max_l, avg_s)
            fp, clen, found = 0, max_l, False
            for b in data[pos + min_s - 64 : pos + min_s]:
                fp = ((fp << 1) + CDC_GEAR[b]) & MASK64
            for off in range(min_s, norm_l):
                fp = ((fp << 1) + CDC_GEAR[data[pos + off]]) & MASK64
                if (fp & mask_strict) == 0:
                    clen, found = off + 1, True
                    break
            if not found:
                for off in range(norm_l, max_l):
                    fp = ((fp << 1) + CDC_GEAR[data[pos + off]]) & MASK64
                    if (fp & mask_relaxed) == 0:
                        clen = off + 1
                        break
        chunk = data[pos : pos + clen]
        sizes.append(clen)
        checksums.append(
            base64.b64encode(hashlib.sha256(chunk).digest()).decode("ascii")
        )
        pos += clen
    doc = {
        "version": "2",
        "files": [
            {"name": "file", "offset": 0, "checksums": checksums, "sizes": sizes}
        ],
    }
    buf = io.BytesIO()
    with gzip.GzipFile(
        filename="", mode="wb", fileobj=buf, compresslevel=9, mtime=0
    ) as gz:
        gz.write(json.dumps(doc, separators=(",", ":")).encode("utf-8"))
    return buf.getvalue()


def sha256_file(path: Path) -> tuple[str, int]:
    h, total = hashlib.sha256(), 0
    with path.open("rb") as f:
        while chunk := f.read(65536):
            h.update(chunk)
            total += len(chunk)
    return h.hexdigest(), total


def sha256_directory(root: Path) -> tuple[str, int]:
    entries: list[tuple[str, str, Path | bytes]] = []

    def collect(current: Path) -> None:
        for child in sorted(current.iterdir(), key=lambda p: p.name):
            if is_macos_junk(child.name):
                continue
            rel = child.relative_to(root).as_posix()
            if child.is_symlink():
                entries.append(
                    (
                        "link",
                        rel,
                        os.readlink(child).encode("utf-8", errors="surrogateescape"),
                    )
                )
            elif child.is_dir():
                collect(child)
            elif child.is_file():
                entries.append(("file", rel, child))

    collect(root)
    h, total = hashlib.sha256(), 0
    for kind, rel, payload in entries:
        h.update(rel.encode("utf-8") + b"\x00")
        if kind == "file" and isinstance(payload, Path):
            h.update(b"file\x00" + int(payload.lstat().st_size).to_bytes(8, "little"))
            with payload.open("rb") as f:
                while chunk := f.read(65536):
                    h.update(chunk)
                    total += len(chunk)
        elif isinstance(payload, bytes):
            h.update(b"link\x00" + payload)
            total += len(payload)
    return h.hexdigest(), total


def sign_ed25519(raw_key: str, message: bytes) -> str:
    openssl_bin = next(
        (
            c
            for c in (
                "/opt/homebrew/bin/openssl",
                "/usr/local/bin/openssl",
                shutil.which("openssl"),
            )
            if c
            and Path(c).is_file()
            and "OpenSSL"
            in subprocess.run(
                [c, "version"], capture_output=True, text=True, check=False
            ).stdout
        ),
        None,
    )
    if not openssl_bin:
        raise RuntimeError(
            "OpenSSL 3+ binary is required when DRAKI_SIGNING_PRIVATE_KEY is set"
        )
    trimmed = raw_key.strip()
    if "BEGIN" in trimmed:
        der = base64.b64decode(
            "".join(
                ln.strip() for ln in trimmed.splitlines() if not ln.startswith("-----")
            )
        )
    else:
        norm = trimmed.replace("-", "+").replace("_", "/")
        der = base64.b64decode(norm + "=" * ((4 - len(norm) % 4) % 4))
    if len(der) == 32:
        der = ED25519_PKCS8_PREFIX + der
    pem = f"-----BEGIN PRIVATE KEY-----\n{base64.encodebytes(der).decode('ascii')}-----END PRIVATE KEY-----\n"
    with tempfile.TemporaryDirectory() as tmp:
        kf, mf = Path(tmp) / "k.pem", Path(tmp) / "m.bin"
        kf.write_text(pem, encoding="utf-8")
        os.chmod(kf, 0o600)
        mf.write_bytes(message)
        res = subprocess.run(
            [
                openssl_bin,
                "pkeyutl",
                "-sign",
                "-inkey",
                str(kf),
                "-rawin",
                "-in",
                str(mf),
            ],
            capture_output=True,
            check=True,
        )
        return base64.b64encode(res.stdout).decode("ascii")


def infer_url_prefix(platforms: dict[str, dict], dmg_name: str) -> tuple[str, bool]:
    for entry in platforms.values():
        raw_url = str(entry.get("url", ""))
        if "://" in raw_url and "/" in raw_url:
            base, tail = raw_url.rsplit("/", 1)
            if tail == dmg_name:
                return f"{base}/", True
            if "/dmg/" in raw_url:
                return f"{raw_url.split('/dmg/', 1)[0]}/", False
        elif raw_url and "/" not in raw_url:
            return "", True
    return "", True


def cmd_pack(args: argparse.Namespace) -> None:
    out_path = Path(args.output)
    out_path.parent.mkdir(parents=True, exist_ok=True)
    gz_bytes = rsyncable_gzip_bytes(build_deterministic_tar_bytes(Path(args.app)))
    tmp_out = out_path.with_name(f".{out_path.name}.tmp")
    tmp_out.write_bytes(gz_bytes)
    tmp_out.replace(out_path)
    if args.blockmap:
        bm_path = Path(args.blockmap)
        tmp_bm = bm_path.with_name(f".{bm_path.name}.tmp")
        tmp_bm.write_bytes(generate_fastcdc_blockmap_gzip(gz_bytes))
        tmp_bm.replace(bm_path)


def cmd_sync_manifest(args: argparse.Namespace) -> None:
    manifest_path, app_path, dmg_path = (
        Path(args.manifest),
        Path(args.app),
        Path(args.dmg),
    )
    targz_path, bm_path = Path(args.targz), Path(args.blockmap)
    data = json.loads(manifest_path.read_text(encoding="utf-8"))
    dmg_sha, dmg_size = sha256_file(dmg_path)
    app_sha, app_size = sha256_directory(app_path)
    targz_sha, targz_size = sha256_file(targz_path)
    bm_sha, _ = sha256_file(bm_path)

    platforms: dict[str, dict] = data.setdefault("platforms", {})
    url_prefix, flat_urls = infer_url_prefix(platforms, dmg_path.name)
    targz_rel = targz_path.name if flat_urls else f"macos/{targz_path.name}"
    bm_rel = bm_path.name if flat_urls else f"macos/{bm_path.name}"

    artifacts: list[dict] = data.setdefault("artifacts", [])
    targz_item = {
        "format": "app",
        "fileName": targz_path.name,
        "relativePath": targz_rel,
        "kind": "file",
        "size": targz_size,
        "sha256": targz_sha,
        "blockmapFile": bm_rel,
        "blockmapSha256": bm_sha,
    }
    saw_targz = False
    for art in artifacts:
        if art.get("format") == "dmg" and art.get("fileName") == dmg_path.name:
            art.update({"sha256": dmg_sha, "size": dmg_size})
            art.pop("blockmapFile", None)
            art.pop("blockmapSha256", None)
        elif (
            art.get("format") == "app"
            and art.get("kind") == "directory"
            and art.get("fileName") == app_path.name
        ):
            art.update({"sha256": app_sha, "size": app_size})
        elif art.get("fileName") == targz_path.name:
            art.update(targz_item)
            saw_targz = True
    if not saw_targz:
        artifacts.append(targz_item)

    targz_url, bm_url = f"{url_prefix}{targz_rel}", f"{url_prefix}{bm_rel}"
    keys = list(platforms.keys())
    for key in (args.platform, data.get("target")):
        if isinstance(key, str) and key and key not in keys:
            keys.append(key)

    signing_key = os.environ.get("DRAKI_SIGNING_PRIVATE_KEY", "").strip()
    art_sig = (
        sign_ed25519(signing_key, targz_path.read_bytes()) if signing_key else None
    )
    ver, pub_date = str(data.get("version", "")), str(data.get("pub_date") or "")

    for key in keys:
        entry: dict[str, object] = {
            "url": targz_url,
            "sha256": targz_sha,
            "size": targz_size,
            "blockmap_url": bm_url,
            "blockmap_sha256": bm_sha,
        }
        if signing_key and art_sig:
            payload = (
                f"draki-update-manifest-v1\nversion={ver}\nplatform={key}\nurl={targz_url}\n"
                f"sha256={targz_sha}\nsize={targz_size}\nblockmap_url={bm_url}\n"
                f"blockmap_sha256={bm_sha}\npub_date={pub_date}\n"
            ).encode()
            entry["signature"] = art_sig
            entry["manifest_signature"] = sign_ed25519(signing_key, payload)
        platforms[key] = entry

    manifest_path.write_text(json.dumps(data, indent=2) + "\n", encoding="utf-8")
    print(
        f"Synced manifest: {targz_path.name} sha256={targz_sha} blockmap_sha256={bm_sha}"
    )


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="cmd", required=True)
    p_pack = sub.add_parser("pack")
    for flag, req in (("--app", True), ("--output", True), ("--blockmap", False)):
        p_pack.add_argument(flag, required=req, default="")
    p_pack.set_defaults(func=cmd_pack)
    p_sync = sub.add_parser("sync-manifest")
    for flag in ("--manifest", "--app", "--dmg", "--targz", "--blockmap", "--platform"):
        p_sync.add_argument(flag, required=True)
    p_sync.set_defaults(func=cmd_sync_manifest)
    parsed = parser.parse_args()
    parsed.func(parsed)


if __name__ == "__main__":
    main()
