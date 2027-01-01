use crown::core::Update;
use crown::hash::{Blake2b256, Hash as DigestHash, Sha256, Sha512, Sm3};
use crown::hazmat::hash::Sha1;
use crown::legacy::hash::md5::Md5;

use super::PreviewItem;

pub fn digest_all(data: &[u8]) -> (String, String, String, String, String, String) {
    let mut sha256 = Sha256::new();
    let mut md5 = Md5::new();
    let mut sha1 = Sha1::new();
    let mut sha512 = Sha512::new();
    let mut blake2b = Blake2b256::new();
    let mut sm3 = Sm3::new();
    sha256.update(data);
    md5.update(data);
    sha1.update(data);
    sha512.update(data);
    blake2b.update(data);
    sm3.update(data);
    (
        hex_encode(&sha256.finalize()),
        hex_encode(&md5.finalize()),
        hex_encode(&sha1.finalize()),
        hex_encode(&sha512.finalize()),
        hex_encode(&blake2b.finalize()),
        hex_encode(&sm3.finalize()),
    )
}

pub(super) fn format_digests(label: &str, data: &[u8]) -> String {
    let (sha256, md5, sha1, sha512, blake2b, sm3) = digest_all(data);
    format!(
        "Input: {label} ({} bytes)\n\nSHA-256:\n{sha256}\n\nMD5:\n{md5}\n\nSM3:\n{sm3}\n\nBLAKE2b-256:\n{blake2b}\n\nSHA-1:\n{sha1}\n\nSHA-512:\n{sha512}",
        data.len()
    )
}

pub(super) fn hash_row(
    id: &str,
    title: &str,
    subtitle: &str,
    badge: &str,
    copy_text: &str,
    preview_body: &str,
    score: i64,
) -> PreviewItem {
    PreviewItem {
        id: id.to_string(),
        title: title.to_string(),
        subtitle: subtitle.to_string(),
        badge: badge.to_string(),
        icon_key: "hash".to_string(),
        swatch_hex: String::new(),
        primary_action: "copy".to_string(),
        payload: copy_text.to_string(),
        copy_text: copy_text.to_string(),
        preview_title: format!("{badge} Digest"),
        preview_subtitle: "Computed live in WebAssembly via Crown".to_string(),
        preview_body: preview_body.to_string(),
        preview_path: String::new(),
        control_kind: String::new(),
        control_key: String::new(),
        control_on: false,
        control_value: String::new(),
        choice_a: String::new(),
        choice_b: String::new(),
        choice_c: String::new(),
        score,
    }
}

pub(super) fn hex_encode(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

pub fn base64_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = *chunk.get(1).unwrap_or(&0) as u32;
        let b2 = *chunk.get(2).unwrap_or(&0) as u32;
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 0x3f) as usize] as char);
        out.push(TABLE[((n >> 12) & 0x3f) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((n >> 6) & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(n & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

pub fn base64_decode(input: &str) -> Option<Vec<u8>> {
    let cleaned: Vec<u8> = input
        .bytes()
        .filter(|b| !b.is_ascii_whitespace())
        .map(|b| match b {
            b'-' => b'+',
            b'_' => b'/',
            other => other,
        })
        .collect();
    if cleaned.len() < 2 {
        return None;
    }
    let mut out = Vec::with_capacity((cleaned.len() * 3) / 4);
    let mut buf: u32 = 0;
    let mut bits: u8 = 0;
    for b in cleaned {
        if b == b'=' {
            break;
        }
        let val = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        buf = (buf << 6) | u32::from(val);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((buf >> bits) & 0xff) as u8);
        }
    }
    Some(out)
}
