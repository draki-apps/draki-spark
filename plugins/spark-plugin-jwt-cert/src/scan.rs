//! PEM and JWT token scanning.

use serde_json::Value;

const PEM_BEGIN: &str = "-----BEGIN CERTIFICATE-----";
const PEM_BEGIN_X509: &str = "-----BEGIN X509 CERTIFICATE-----";
const PEM_END: &str = "-----END CERTIFICATE-----";
const PEM_END_X509: &str = "-----END X509 CERTIFICATE-----";

pub(super) fn contains_pem_certificate(text: &str) -> bool {
    text.contains(PEM_BEGIN) || text.contains(PEM_BEGIN_X509)
}

pub(super) fn pem_certificate_block(bytes: &[u8]) -> Option<&str> {
    let text = std::str::from_utf8(bytes).ok()?;
    if !contains_pem_certificate(text) {
        return None;
    }
    let (start, end_marker) = if let Some(start) = text.find(PEM_BEGIN) {
        (start, PEM_END)
    } else {
        let start = text.find(PEM_BEGIN_X509)?;
        (start, PEM_END_X509)
    };
    let end_rel = text[start..].find(end_marker)?;
    let end = start + end_rel + end_marker.len();
    Some(&text[start..end])
}

pub(super) fn find_jwt(text: &str) -> Option<&str> {
    let trimmed = text.trim();
    if looks_like_jwt(trimmed) {
        return Some(trim_token(trimmed));
    }
    text.split_whitespace()
        .find(|token| looks_like_jwt(token))
        .map(trim_token)
}

pub(super) fn looks_like_jwt(token: &str) -> bool {
    let token = trim_token(token);
    let token = token
        .strip_prefix("Bearer ")
        .or_else(|| token.strip_prefix("bearer "))
        .unwrap_or(token)
        .trim();
    let mut parts = token.split('.');
    let (Some(header), Some(payload), Some(signature)) = (parts.next(), parts.next(), parts.next())
    else {
        return false;
    };
    if parts.next().is_some()
        || !header.starts_with("eyJ")
        || header.is_empty()
        || payload.is_empty()
    {
        return false;
    }
    let Ok(header_raw) = base64url_decode(header).ok_or(()) else {
        return false;
    };
    if base64url_decode(payload).is_none() {
        return false;
    }
    if !signature.is_empty() && base64url_decode(signature).is_none() {
        return false;
    }
    serde_json::from_slice::<Value>(&header_raw)
        .ok()
        .is_some_and(|value| value.is_object())
}

pub(super) fn is_cert_name(name: &str) -> bool {
    let file = name.rsplit('/').next().unwrap_or(name);
    let file = file.rsplit('\\').next().unwrap_or(file);
    let Some((_, ext)) = file.rsplit_once('.') else {
        return false;
    };
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "pem" | "crt" | "cer" | "der"
    )
}

pub(super) fn trim_token(token: &str) -> &str {
    token.trim().trim_matches(|ch: char| {
        matches!(
            ch,
            '"' | '\'' | ',' | ';' | '(' | ')' | '<' | '>' | '[' | ']'
        )
    })
}

pub(super) fn base64url_decode(input: &str) -> Option<Vec<u8>> {
    if input.is_empty() {
        return Some(Vec::new());
    }
    let bytes = input.as_bytes();
    let mut pad_from = bytes.len();
    for (index, byte) in bytes.iter().copied().enumerate() {
        if byte == b'=' {
            pad_from = index;
            break;
        }
        b64_value(byte)?;
    }
    if bytes[pad_from..].iter().any(|byte| *byte != b'=') {
        return None;
    }
    let pad_chars = bytes.len() - pad_from;
    if pad_chars > 2 || (pad_chars > 0 && !bytes.len().is_multiple_of(4)) {
        return None;
    }
    let data = &bytes[..pad_from];
    if data.len() % 4 == 1 {
        return None;
    }
    let mut out = Vec::with_capacity(data.len() / 4 * 3 + 2);
    let mut index = 0;
    while index + 4 <= data.len() {
        let n0 = b64_value(data[index])?;
        let n1 = b64_value(data[index + 1])?;
        let n2 = b64_value(data[index + 2])?;
        let n3 = b64_value(data[index + 3])?;
        out.push((n0 << 2) | (n1 >> 4));
        out.push((n1 << 4) | (n2 >> 2));
        out.push((n2 << 6) | n3);
        index += 4;
    }
    match data.len() - index {
        0 => {}
        2 => {
            let n0 = b64_value(data[index])?;
            let n1 = b64_value(data[index + 1])?;
            out.push((n0 << 2) | (n1 >> 4));
        }
        3 => {
            let n0 = b64_value(data[index])?;
            let n1 = b64_value(data[index + 1])?;
            let n2 = b64_value(data[index + 2])?;
            out.push((n0 << 2) | (n1 >> 4));
            out.push((n1 << 4) | (n2 >> 2));
        }
        _ => return None,
    }
    Some(out)
}

pub(super) fn b64_value(byte: u8) -> Option<u8> {
    match byte {
        b'A'..=b'Z' => Some(byte - b'A'),
        b'a'..=b'z' => Some(byte - b'a' + 26),
        b'0'..=b'9' => Some(byte - b'0' + 52),
        b'-' => Some(62),
        b'_' => Some(63),
        _ => None,
    }
}
