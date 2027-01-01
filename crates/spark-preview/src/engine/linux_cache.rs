//! Freedesktop Thumbnail Managing Standard URI encoder, RFC 1321 MD5, and cache lookup.

use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use super::{MAX_DIRECT_IMAGE_BYTES, png_dimensions};

pub(super) const PNG_SIGNATURE: &[u8; 8] = b"\x89PNG\r\n\x1a\n";

const MD5_SHIFTS: [u32; 64] = [
    7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 5, 9, 14, 20, 5, 9, 14, 20, 5, 9,
    14, 20, 5, 9, 14, 20, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 6, 10, 15,
    21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21,
];

const MD5_K: [u32; 64] = [
    0xd76a_a478,
    0xe8c7_b756,
    0x2420_70db,
    0xc1bd_ceee,
    0xf57c_0faf,
    0x4787_c62a,
    0xa830_4613,
    0xfd46_9501,
    0x6980_98d8,
    0x8b44_f7af,
    0xffff_5bb1,
    0x895c_d7be,
    0x6b90_1122,
    0xfd98_7193,
    0xa679_438e,
    0x49b4_0821,
    0xf61e_2562,
    0xc040_b340,
    0x265e_5a51,
    0xe9b6_c7aa,
    0xd62f_105d,
    0x0244_1453,
    0xd8a1_e681,
    0xe7d3_fbc8,
    0x21e1_cde6,
    0xc337_07d6,
    0xf4d5_0d87,
    0x455a_14ed,
    0xa9e3_e905,
    0xfcef_a3f8,
    0x676f_02d9,
    0x8d2a_4c8a,
    0xfffa_3942,
    0x8771_f681,
    0x6d9d_6122,
    0xfde5_380c,
    0xa4be_ea44,
    0x4bde_cfa9,
    0xf6bb_4b60,
    0xbebf_bc70,
    0x289b_7ec6,
    0xeaa1_27fa,
    0xd4ef_3085,
    0x0488_1d05,
    0xd9d4_d039,
    0xe6db_99e5,
    0x1fa2_7cf8,
    0xc4ac_5665,
    0xf429_2244,
    0x432a_ff97,
    0xab94_23a7,
    0xfc93_a039,
    0x655b_59c3,
    0x8f0c_cc92,
    0xffef_f47d,
    0x8584_5dd1,
    0x6fa8_7e4f,
    0xfe2c_e6e0,
    0xa301_4314,
    0x4e08_11a1,
    0xf753_7e82,
    0xbd3a_f235,
    0x2ad7_d2bb,
    0xeb86_d391,
];

/// Canonical RFC 3986 `file://` URI matching GLib's `g_filename_to_uri` / Freedesktop spec.
#[cfg_attr(not(any(target_os = "linux", test)), allow(dead_code))]
pub(crate) fn freedesktop_file_uri(path: &Path) -> String {
    let canonical = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        file_uri_from_bytes(canonical.as_os_str().as_bytes())
    }
    #[cfg(not(unix))]
    {
        let normalized = canonical.to_string_lossy().replace('\\', "/");
        let stripped = normalized.trim_start_matches("//?/");
        file_uri_from_bytes(stripped.as_bytes())
    }
}

#[cfg_attr(not(any(target_os = "linux", test)), allow(dead_code))]
pub(crate) fn file_uri_from_bytes(raw: &[u8]) -> String {
    let mut uri = String::with_capacity(raw.len() + 16);
    uri.push_str("file://");
    if raw.first() != Some(&b'/') {
        uri.push('/');
    }
    for &byte in raw {
        if is_uri_path_allowed(byte) {
            uri.push(char::from(byte));
        } else {
            const HEX: &[u8; 16] = b"0123456789ABCDEF";
            uri.push('%');
            uri.push(char::from(HEX[usize::from(byte >> 4)]));
            uri.push(char::from(HEX[usize::from(byte & 0x0f)]));
        }
    }
    uri
}

/// RFC 3986 `pchar` (`unreserved` / `sub-delims` / `:` / `@`) plus `/` path separator.
const fn is_uri_path_allowed(byte: u8) -> bool {
    matches!(
        byte,
        b'A'..=b'Z'
            | b'a'..=b'z'
            | b'0'..=b'9'
            | b'-'
            | b'.'
            | b'_'
            | b'~'
            | b'!'
            | b'$'
            | b'&'
            | b'\''
            | b'('
            | b')'
            | b'*'
            | b'+'
            | b','
            | b';'
            | b'='
            | b':'
            | b'@'
            | b'/'
    )
}

/// Lowercase 32-char hexadecimal MD5 digest (RFC 1321) without external crates.
#[cfg_attr(not(any(target_os = "linux", test)), allow(dead_code))]
pub(crate) fn md5_hex(data: &[u8]) -> String {
    let bit_len = (data.len() as u64).wrapping_mul(8);
    let rem = (data.len() + 1) % 64;
    let pad_zeros = if rem <= 56 { 56 - rem } else { 120 - rem };
    let mut msg = Vec::with_capacity(data.len() + 1 + pad_zeros + 8);
    msg.extend_from_slice(data);
    msg.push(0x80);
    msg.resize(msg.len() + pad_zeros, 0);
    msg.extend_from_slice(&bit_len.to_le_bytes());

    let (mut a0, mut b0, mut c0, mut d0) = (
        0x6745_2301u32,
        0xefcd_ab89u32,
        0x98ba_dcfeu32,
        0x1032_5476u32,
    );
    for chunk in msg.as_chunks::<64>().0 {
        let mut m = [0u32; 16];
        for (slot, word) in m.iter_mut().zip(chunk.as_chunks::<4>().0) {
            *slot = u32::from_le_bytes(*word);
        }
        let (mut a, mut b, mut c, mut d) = (a0, b0, c0, d0);
        for i in 0..64 {
            let (f, g) = match i {
                0..=15 => ((b & c) | (!b & d), i),
                16..=31 => ((d & b) | (!d & c), (5 * i + 1) % 16),
                32..=47 => (b ^ c ^ d, (3 * i + 5) % 16),
                _ => (c ^ (b | !d), (7 * i) % 16),
            };
            let temp = d;
            d = c;
            c = b;
            let sum = a.wrapping_add(f).wrapping_add(MD5_K[i]).wrapping_add(m[g]);
            b = b.wrapping_add(sum.rotate_left(MD5_SHIFTS[i]));
            a = temp;
        }
        a0 = a0.wrapping_add(a);
        b0 = b0.wrapping_add(b);
        c0 = c0.wrapping_add(c);
        d0 = d0.wrapping_add(d);
    }

    let mut digest = [0u8; 16];
    for (idx, word) in [a0, b0, c0, d0].into_iter().enumerate() {
        digest[idx * 4..idx * 4 + 4].copy_from_slice(&word.to_le_bytes());
    }
    let mut out = String::with_capacity(32);
    const HEX: &[u8; 16] = b"0123456789abcdef";
    for byte in digest {
        out.push(char::from(HEX[usize::from(byte >> 4)]));
        out.push(char::from(HEX[usize::from(byte & 0x0f)]));
    }
    out
}

#[cfg_attr(not(any(target_os = "linux", test)), allow(dead_code))]
pub(crate) fn freedesktop_thumbnail_filename(path: &Path) -> String {
    let uri = freedesktop_file_uri(path);
    format!("{}.png", md5_hex(uri.as_bytes()))
}

#[cfg_attr(not(any(target_os = "linux", test)), allow(dead_code))]
pub(crate) fn lookup_freedesktop_thumbnail_in(
    thumbnail_roots: &[PathBuf],
    source: &Path,
) -> Option<Vec<u8>> {
    let filename = freedesktop_thumbnail_filename(source);
    let source_mtime = std::fs::metadata(source)
        .ok()
        .and_then(|meta| meta.modified().ok())
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map(|dur| dur.as_secs());

    for root in thumbnail_roots {
        for tier in ["large", "normal"] {
            let candidate = root.join(tier).join(&filename);
            let Ok(meta) = std::fs::metadata(&candidate) else {
                continue;
            };
            if !meta.is_file() || meta.len() == 0 || meta.len() > MAX_DIRECT_IMAGE_BYTES {
                continue;
            }
            let Ok(bytes) = std::fs::read(&candidate) else {
                continue;
            };
            if !bytes.starts_with(PNG_SIGNATURE) || png_dimensions(&bytes).is_none() {
                continue;
            }
            if let (Some(expected), Some(recorded)) = (source_mtime, png_thumb_mtime(&bytes))
                && expected != recorded
            {
                continue;
            }
            return Some(bytes);
        }
    }
    None
}

fn png_thumb_mtime(png: &[u8]) -> Option<u64> {
    if !png.starts_with(PNG_SIGNATURE) {
        return None;
    }
    let mut offset = 8usize;
    while offset.checked_add(12)? <= png.len() {
        let len = u32::from_be_bytes(png[offset..offset + 4].try_into().ok()?) as usize;
        let kind = &png[offset + 4..offset + 8];
        let body_start = offset + 8;
        let body_end = body_start.checked_add(len)?;
        let next = body_end.checked_add(4)?;
        if next > png.len() {
            break;
        }
        if kind == b"tEXt" {
            if let Some(rest) = png[body_start..body_end].strip_prefix(b"Thumb::MTime\0") {
                return std::str::from_utf8(rest).ok()?.trim().parse::<u64>().ok();
            }
        } else if kind == b"IDAT" || kind == b"IEND" {
            break;
        }
        offset = next;
    }
    None
}
