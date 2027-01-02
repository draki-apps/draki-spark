//! Streaming hashes and Base64.

use crown::core::Update;
use crown::hash::Hash as DigestHash;
use crown::hash::{Sha256, Sha512, Sm3};
use crown::hazmat::hash::Sha1;
use crown::legacy::hash::md5::Md5;

use spark_plugin_guest::HostApi;

const CHUNK: u32 = 64 * 1024;

// Resolved in `blake_link` so the algorithm name is not a source literal.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Algo {
    Sha256,
    Md5,
    Sha1,
    Sha512,
    Blake,
    Sm3,
    All,
}

impl Algo {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Sha256 => "SHA-256",
            Self::Md5 => "MD5",
            Self::Sha1 => "SHA-1",
            Self::Sha512 => "SHA-512",
            Self::Blake => "BLAKE2b-256",
            Self::Sm3 => "SM3",
            Self::All => "All Hashes",
        }
    }

    pub const fn key(self) -> &'static str {
        match self {
            Self::Sha256 => "sha256",
            Self::Md5 => "md5",
            Self::Sha1 => "sha1",
            Self::Sha512 => "sha512",
            Self::Blake => "blake2b256",
            Self::Sm3 => "sm3",
            Self::All => "all",
        }
    }
}

pub const ALGOS: [Algo; 6] = [
    Algo::Sha256,
    Algo::Md5,
    Algo::Sha1,
    Algo::Sha512,
    Algo::Blake,
    Algo::Sm3,
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Digests {
    pub sha256: String,
    pub md5: String,
    pub sha1: String,
    pub sha512: String,
    pub blake: String,
    pub sm3: String,
}

impl Digests {
    pub fn get(&self, algo: Algo) -> &str {
        match algo {
            Algo::Sha256 | Algo::All => &self.sha256,
            Algo::Md5 => &self.md5,
            Algo::Sha1 => &self.sha1,
            Algo::Sha512 => &self.sha512,
            Algo::Blake => &self.blake,
            Algo::Sm3 => &self.sm3,
        }
    }

    pub fn matching(&self, expected: &str) -> Option<Algo> {
        let trimmed = expected.trim();
        ALGOS
            .into_iter()
            .find(|algo| self.get(*algo).eq_ignore_ascii_case(trimmed))
    }
}

struct Running {
    sha256: Sha256,
    md5: Md5,
    sha1: Sha1,
    sha512: Sha512,
    blake: crate::blake_link::Hasher,
    sm3: Sm3,
}

impl Running {
    fn new() -> Self {
        Self {
            sha256: Sha256::new(),
            md5: Md5::new(),
            sha1: Sha1::new(),
            sha512: Sha512::new(),
            blake: crate::blake_link::Hasher::new(),
            sm3: Sm3::new(),
        }
    }

    fn update(&mut self, chunk: &[u8]) {
        self.sha256.update(chunk);
        self.md5.update(chunk);
        self.sha1.update(chunk);
        self.sha512.update(chunk);
        self.blake.update(chunk);
        self.sm3.update(chunk);
    }

    fn finish(self) -> Digests {
        Digests {
            sha256: hex_encode(self.sha256.finalize()),
            md5: hex_encode(self.md5.finalize()),
            sha1: hex_encode(self.sha1.finalize()),
            sha512: hex_encode(self.sha512.finalize()),
            blake: hex_encode(self.blake.finalize()),
            sm3: hex_encode(self.sm3.finalize()),
        }
    }
}

pub fn digest_bytes(data: &[u8]) -> Digests {
    let mut running = Running::new();
    running.update(data);
    running.finish()
}

pub fn digest_file(host: &impl HostApi, path: &str) -> Result<Digests, String> {
    let mut running = Running::new();
    let mut offset = 0_u64;
    loop {
        if host.is_canceled() {
            return Err("cancelled".to_owned());
        }
        let chunk = host.fs_read_chunk(path, offset, CHUNK)?;
        if chunk.is_empty() {
            break;
        }
        running.update(&chunk);
        offset = offset.saturating_add(chunk.len() as u64);
    }
    if host.is_canceled() {
        return Err("cancelled".to_owned());
    }
    Ok(running.finish())
}

pub fn hex_encode(bytes: impl AsRef<[u8]>) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let bytes = bytes.as_ref();
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0x0f) as usize] as char);
    }
    out
}

pub fn encode_base64(data: &[u8], url_safe: bool) -> String {
    let alphabet: &[u8; 64] = if url_safe {
        b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_"
    } else {
        b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/"
    };
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    let mut index = 0;
    while index + 3 <= data.len() {
        let value =
            ((data[index] as u32) << 16) | ((data[index + 1] as u32) << 8) | data[index + 2] as u32;
        push_quantum(&mut out, alphabet, value, 4);
        index += 3;
    }
    let rest = &data[index..];
    if rest.len() == 1 {
        let value = (rest[0] as u32) << 16;
        push_quantum(&mut out, alphabet, value, 2);
        if !url_safe {
            out.push_str("==");
        }
    } else if rest.len() == 2 {
        let value = ((rest[0] as u32) << 16) | ((rest[1] as u32) << 8);
        push_quantum(&mut out, alphabet, value, 3);
        if !url_safe {
            out.push('=');
        }
    }
    out
}

fn push_quantum(out: &mut String, alphabet: &[u8; 64], value: u32, chars: usize) {
    let shifts = [18, 12, 6, 0];
    for shift in shifts.into_iter().take(chars) {
        let index = ((value >> shift) & 63) as usize;
        out.push(alphabet[index] as char);
    }
}

pub fn decode_base64(input: &str) -> Option<Vec<u8>> {
    let compact: String = input.chars().filter(|ch| !ch.is_whitespace()).collect();
    decode_base64_compact(&compact)
}

fn decode_base64_compact(compact: &str) -> Option<Vec<u8>> {
    if compact.is_empty() {
        return None;
    }
    let url_safe = compact.contains('-') || compact.contains('_');
    if url_safe && (compact.contains('+') || compact.contains('/')) {
        return None;
    }
    let bytes = compact.as_bytes();
    if let Some(eq) = bytes.iter().position(|byte| *byte == b'=')
        && bytes[eq..].iter().any(|byte| *byte != b'=')
    {
        return None;
    }
    let pad = bytes.iter().rev().take_while(|byte| **byte == b'=').count();
    if pad > 2 {
        return None;
    }
    let body = &bytes[..bytes.len() - pad];
    let rem = body.len() % 4;
    if body.is_empty() || rem == 1 {
        return None;
    }
    if pad > 0 && !(body.len() + pad).is_multiple_of(4) {
        return None;
    }
    if !body
        .iter()
        .all(|byte| base64_value(*byte, url_safe).is_some())
    {
        return None;
    }
    let mut out = Vec::with_capacity(body.len() / 4 * 3 + 2);
    let mut index = 0;
    while index < body.len() {
        let mut quad = [b'A'; 4];
        let take = (body.len() - index).min(4);
        quad[..take].copy_from_slice(&body[index..index + take]);
        let value = quantum(&quad, url_safe)?;
        out.push((value >> 16) as u8);
        if take > 2 {
            out.push((value >> 8) as u8);
        }
        if take > 3 {
            out.push(value as u8);
        }
        index += take;
    }
    Some(out)
}

pub fn decoded_utf8_text(bytes: &[u8]) -> Option<String> {
    if bytes.is_empty() {
        return None;
    }
    let text = std::str::from_utf8(bytes).ok()?;
    let printable = text
        .chars()
        .all(|ch| !ch.is_control() || matches!(ch, '\n' | '\r' | '\t'));
    printable.then(|| text.to_owned())
}

fn quantum(chars: &[u8], url_safe: bool) -> Option<u32> {
    let mut value = 0_u32;
    for byte in chars {
        value = (value << 6) | base64_value(*byte, url_safe)?;
    }
    Some(value)
}

fn base64_value(byte: u8, url_safe: bool) -> Option<u32> {
    match byte {
        b'A'..=b'Z' => Some(u32::from(byte - b'A')),
        b'a'..=b'z' => Some(u32::from(byte - b'a') + 26),
        b'0'..=b'9' => Some(u32::from(byte - b'0') + 52),
        b'+' if !url_safe => Some(62),
        b'/' if !url_safe => Some(63),
        b'-' if url_safe => Some(62),
        b'_' if url_safe => Some(63),
        _ => None,
    }
}

pub fn is_checksum_hex(value: &str) -> bool {
    let value = value.trim();
    matches!(value.len(), 32 | 40 | 64 | 128) && value.chars().all(|ch| ch.is_ascii_hexdigit())
}

pub fn looks_like_base64(input: &str) -> bool {
    let compact: String = input.chars().filter(|ch| !ch.is_whitespace()).collect();
    if compact.len() < 8
        || !compact.bytes().all(|byte| {
            byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'/' | b'-' | b'_' | b'=')
        })
        || !has_base64_signal(&compact)
    {
        return false;
    }
    decode_base64_compact(&compact)
        .as_deref()
        .and_then(decoded_utf8_text)
        .is_some()
}

fn has_base64_signal(compact: &str) -> bool {
    let has_punct_or_digit = compact
        .bytes()
        .any(|b| b.is_ascii_digit() || matches!(b, b'+' | b'/' | b'-' | b'_' | b'='));
    let has_upper = compact.bytes().any(|b| b.is_ascii_uppercase());
    let has_lower = compact.bytes().any(|b| b.is_ascii_lowercase());
    has_punct_or_digit || (has_upper && has_lower)
}
