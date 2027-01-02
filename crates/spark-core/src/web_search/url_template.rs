use std::fs::File;
use std::io::Read;
use std::path::Path;

pub(super) const MAX_WEB_SEARCH_CONFIG_BYTES: usize = 256 * 1024;
const MAX_TEMPLATE_BYTES: usize = 4_096;
const HEX_UPPER: &[u8; 16] = b"0123456789ABCDEF";

/// Validates that `template` is an `http://` or `https://` URL template with a non-empty host
/// and zero control or whitespace characters.
pub fn is_allowed_search_url_template(template: &str) -> bool {
    if template.is_empty() || template.len() > MAX_TEMPLATE_BYTES {
        return false;
    }
    if template
        .chars()
        .any(|ch| ch.is_control() || ch.is_whitespace())
    {
        return false;
    }
    if !has_http_scheme_prefix(template) {
        return false;
    }
    let probe = apply_template(template, "spark");
    let Ok(parsed) = url::Url::parse(&probe) else {
        return false;
    };
    matches!(parsed.scheme(), "http" | "https")
        && parsed.host_str().is_some_and(|host| !host.is_empty())
}

/// RFC-3986 percent-encoding of UTF-8 query text (`ALPHA / DIGIT / "-" / "." / "_" / "~"` stay
/// unescaped; all other UTF-8 bytes become uppercase `%XX`).
pub fn encode_query_rfc3986(query: &str) -> String {
    let cap = query
        .bytes()
        .map(|byte| if is_rfc3986_unreserved(byte) { 1 } else { 3 })
        .sum();
    let mut encoded = String::with_capacity(cap);
    for byte in query.bytes() {
        if is_rfc3986_unreserved(byte) {
            encoded.push(byte as char);
        } else {
            encoded.push('%');
            encoded.push(HEX_UPPER[usize::from(byte >> 4)] as char);
            encoded.push(HEX_UPPER[usize::from(byte & 0x0F)] as char);
        }
    }
    encoded
}

#[inline]
const fn is_rfc3986_unreserved(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~')
}

fn has_http_scheme_prefix(template: &str) -> bool {
    template
        .get(..8)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("https://"))
        || template
            .get(..7)
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case("http://"))
}

pub(super) fn normalize_http_scheme(template: &str) -> String {
    if let Some(rest) = template.get(8..)
        && template
            .get(..8)
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case("https://"))
    {
        return format!("https://{rest}");
    }
    if let Some(rest) = template.get(7..)
        && template
            .get(..7)
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case("http://"))
    {
        return format!("http://{rest}");
    }
    template.to_owned()
}

pub(super) fn apply_template(template: &str, query: &str) -> String {
    if !template.contains("%s") {
        return template.to_string();
    }
    let encoded = encode_query_rfc3986(query);
    let mut parts = template.split("%s");
    let Some(first) = parts.next() else {
        return template.to_string();
    };
    let mut out = String::with_capacity(template.len() + encoded.len());
    out.push_str(first);
    for part in parts {
        out.push_str(&encoded);
        out.push_str(part);
    }
    out
}

pub(super) fn read_bounded_text(path: &Path, max_bytes: usize) -> Option<String> {
    let file = File::open(path).ok()?;
    let meta = file.metadata().ok()?;
    if meta.is_dir() {
        return None;
    }
    let max_u64 = u64::try_from(max_bytes).unwrap_or(u64::MAX);
    if meta.is_file() && meta.len() > max_u64 {
        return None;
    }
    let initial_cap = usize::try_from(meta.len()).unwrap_or(0).min(max_bytes);
    let mut bytes = Vec::with_capacity(initial_cap);
    file.take(max_u64.saturating_add(1))
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() > max_bytes {
        return None;
    }
    String::from_utf8(bytes).ok()
}
