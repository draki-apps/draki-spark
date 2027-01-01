//! Quicklink file loading and placeholder expansion.

use serde::Deserialize;

#[derive(Debug, Clone, Deserialize)]
struct QuicklinkFile {
    quicklinks: Vec<QuicklinkEntry>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct QuicklinkEntry {
    pub id: String,
    pub name: String,
    pub keyword: String,
    pub url_template: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resolved {
    pub value: String,
    pub is_path: bool,
}

pub fn decode_entries(bytes: &[u8]) -> Result<Vec<QuicklinkEntry>, String> {
    if bytes.iter().all(u8::is_ascii_whitespace) {
        return Ok(default_entries());
    }
    if let Ok(file) = serde_json::from_slice::<QuicklinkFile>(bytes) {
        return Ok(file.quicklinks);
    }
    serde_json::from_slice::<Vec<QuicklinkEntry>>(bytes).map_err(|err| err.to_string())
}

pub fn default_entries() -> Vec<QuicklinkEntry> {
    vec![
        entry(
            "crates-io",
            "Crates.io",
            "crate",
            "https://crates.io/search?q={query}",
        ),
        entry(
            "npm",
            "npm",
            "npm",
            "https://www.npmjs.com/search?q={query}",
        ),
        entry(
            "mdn-docs",
            "MDN Docs",
            "mdn",
            "https://developer.mozilla.org/en-US/search?q={query}",
        ),
    ]
}

fn entry(id: &str, name: &str, keyword: &str, url_template: &str) -> QuicklinkEntry {
    QuicklinkEntry {
        id: id.into(),
        name: name.into(),
        keyword: keyword.into(),
        url_template: url_template.into(),
    }
}

pub fn resolve(template: &str, arg: Option<&str>) -> Resolved {
    let Some(arg) = arg else {
        return if is_local_path(template) {
            Resolved {
                value: expand_home(&local_base(template)),
                is_path: true,
            }
        } else {
            Resolved {
                value: url_base(template),
                is_path: false,
            }
        };
    };
    let expanded = expand_placeholders(template, arg, &encode_query_component(arg));
    if is_local_path(template) || is_local_path(&expanded) {
        Resolved {
            value: expand_home(&expanded),
            is_path: true,
        }
    } else {
        Resolved {
            value: expanded,
            is_path: false,
        }
    }
}

fn expand_placeholders(template: &str, raw: &str, encoded: &str) -> String {
    let mut out = String::with_capacity(template.len() + raw.len());
    let mut rest = template;
    while let Some((index, token)) = earliest_placeholder(rest) {
        out.push_str(&rest[..index]);
        out.push_str(if token == "{raw_query}" { raw } else { encoded });
        rest = &rest[index + token.len()..];
    }
    out.push_str(rest);
    out
}

fn earliest_placeholder(text: &str) -> Option<(usize, &'static str)> {
    let query_at = text.find("{query}");
    let raw_at = text.find("{raw_query}");
    match (query_at, raw_at) {
        (Some(query_at), Some(raw_at)) if raw_at < query_at => Some((raw_at, "{raw_query}")),
        (Some(query_at), _) => Some((query_at, "{query}")),
        (None, Some(raw_at)) => Some((raw_at, "{raw_query}")),
        (None, None) => None,
    }
}

fn encode_query_component(input: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut encoded = String::new();
    for byte in input.as_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                encoded.push(*byte as char)
            }
            _ => {
                encoded.push('%');
                encoded.push(HEX[(*byte >> 4) as usize] as char);
                encoded.push(HEX[(*byte & 0x0f) as usize] as char);
            }
        }
    }
    encoded
}

fn url_base(template: &str) -> String {
    let Some((index, _)) = earliest_placeholder(template) else {
        return template.to_owned();
    };
    let head = &template[..index];
    if let Some(cut) = head.find(['?', '#']) {
        return head[..cut].to_owned();
    }
    if let Some(slash) = head.rfind('/') {
        return head[..=slash].to_owned();
    }
    head.to_owned()
}

fn local_base(template: &str) -> String {
    let Some((index, _)) = earliest_placeholder(template) else {
        return template.to_owned();
    };
    let head = &template[..index];
    if let Some(slash) = head.rfind('/') {
        head[..=slash].to_owned()
    } else {
        head.to_owned()
    }
}

fn is_local_path(value: &str) -> bool {
    value.starts_with('/') || value.starts_with('~') || value.starts_with("./")
}

fn expand_home(path: &str) -> String {
    path.to_owned()
}
