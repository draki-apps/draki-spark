//! PEM and JWT token scanning.

use serde_json::Value;

const PEM_BEGIN: &[u8] = b"-----BEGIN CERTIFICATE-----";
const PEM_BEGIN_X509: &[u8] = b"-----BEGIN X509 CERTIFICATE-----";
const PEM_END: &[u8] = b"-----END CERTIFICATE-----";
const PEM_END_X509: &[u8] = b"-----END X509 CERTIFICATE-----";

const JOSE_HEADER_KEYS: &[&str] = &[
    "alg", "typ", "kid", "enc", "cty", "jku", "jwk", "x5c", "x5t", "crit",
];

pub(super) fn contains_pem_certificate(text: &str) -> bool {
    find_subslice(text.as_bytes(), PEM_BEGIN).is_some()
        || find_subslice(text.as_bytes(), PEM_BEGIN_X509).is_some()
}

pub(super) fn pem_certificate_block(bytes: &[u8]) -> Option<&str> {
    let (start, end_marker) = if let Some(start) = find_subslice(bytes, PEM_BEGIN) {
        (start, PEM_END)
    } else {
        let start = find_subslice(bytes, PEM_BEGIN_X509)?;
        (start, PEM_END_X509)
    };
    let end_rel = find_subslice(&bytes[start..], end_marker)?;
    let end = start + end_rel + end_marker.len();
    std::str::from_utf8(&bytes[start..end]).ok()
}

fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || haystack.len() < needle.len() {
        return None;
    }
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

pub(super) fn strip_bearer(token: &str) -> &str {
    let trimmed = trim_token(token);
    if let Some(prefix) = trimmed.get(..6)
        && prefix.eq_ignore_ascii_case("bearer")
    {
        let rest = &trimmed[6..];
        if rest.starts_with(char::is_whitespace) {
            return trim_token(rest.trim_start());
        }
    }
    trimmed
}

pub(super) fn compact_jwt_candidate(text: &str) -> String {
    let stripped = strip_bearer(text);
    if stripped.contains(char::is_whitespace) && stripped.matches('.').count() == 2 {
        stripped.chars().filter(|ch| !ch.is_whitespace()).collect()
    } else {
        stripped.to_owned()
    }
}

pub(super) fn find_jwt(text: &str) -> Option<String> {
    let candidate = compact_jwt_candidate(text);
    if looks_like_jwt(&candidate) {
        return Some(candidate);
    }
    text.split_whitespace().find_map(|token| {
        let cleaned = strip_bearer(token);
        looks_like_jwt(cleaned).then(|| cleaned.to_owned())
    })
}

pub(super) fn looks_like_jwt(token: &str) -> bool {
    let token = strip_bearer(token);
    let mut parts = token.split('.');
    let (Some(header), Some(payload), Some(signature)) = (parts.next(), parts.next(), parts.next())
    else {
        return false;
    };
    if parts.next().is_some()
        || !has_json_b64_prefix(header)
        || header.is_empty()
        || payload.is_empty()
    {
        return false;
    }
    let Some(header_raw) = base64url_decode(header) else {
        return false;
    };
    let Some(payload_raw) = base64url_decode(payload) else {
        return false;
    };
    if !signature.is_empty() && base64url_decode(signature).is_none() {
        return false;
    }
    let header_ok = serde_json::from_slice::<Value>(&header_raw)
        .ok()
        .and_then(|value| value.as_object().cloned())
        .is_some_and(|obj| JOSE_HEADER_KEYS.iter().any(|key| obj.contains_key(*key)));
    let payload_ok = serde_json::from_slice::<Value>(&payload_raw)
        .ok()
        .is_some_and(|value| value.is_object());
    header_ok && payload_ok
}

fn has_json_b64_prefix(header: &str) -> bool {
    header.starts_with("eyJ")
        || header.starts_with("eyA")
        || header.starts_with("ew")
        || header.starts_with("e3")
}

pub(super) fn is_cert_name(name: &str) -> bool {
    let file = name.rsplit(['/', '\\']).next().unwrap_or(name);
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
    let data = &bytes[..pad_from];
    let rem = data.len() % 4;
    if pad_chars > 2 || rem == 1 || (rem == 0 && pad_chars > 0) || (rem == 3 && pad_chars > 1) {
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
        b'-' | b'+' => Some(62),
        b'_' | b'/' => Some(63),
        _ => None,
    }
}
