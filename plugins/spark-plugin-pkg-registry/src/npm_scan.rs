//! package.json dependency scanner.

use super::manifest::{JsonFrame, ManifestDep};
use super::toml_lex::utf8_width;

pub(super) fn scan_package_json(content: &str) -> Vec<ManifestDep> {
    let bytes = content.as_bytes();
    let mut index = 0;
    let mut stack: Vec<JsonFrame> = Vec::new();
    let mut pending: Option<String> = None;
    let mut found = Vec::new();
    while index < bytes.len() {
        match bytes[index] {
            b' ' | b'\t' | b'\n' | b'\r' | b',' | b':' => index += 1,
            b'/' if bytes.get(index + 1) == Some(&b'/') => {
                index += 2;
                while index < bytes.len() && bytes[index] != b'\n' {
                    index += 1;
                }
            }
            b'/' if bytes.get(index + 1) == Some(&b'*') => {
                index += 2;
                while index + 1 < bytes.len() && !(bytes[index] == b'*' && bytes[index + 1] == b'/')
                {
                    index += 1;
                }
                index = (index + 2).min(bytes.len());
            }
            b'{' => {
                stack.push(JsonFrame::Object {
                    key: pending.take(),
                });
                index += 1;
            }
            b'[' => {
                pending = None;
                stack.push(JsonFrame::Array);
                index += 1;
            }
            b'}' | b']' => {
                stack.pop();
                pending = None;
                index += 1;
            }
            b'"' => {
                let Some((end, _decoded)) = parse_json_string(bytes, index) else {
                    break;
                };
                if end <= index {
                    break;
                }
                let next = peek_non_ws(bytes, end);
                let in_object = matches!(stack.last(), Some(JsonFrame::Object { .. }));
                if in_object && next == Some(b':') {
                    let key = content.get(index + 1..end - 1).unwrap_or("").to_owned();
                    pending = Some(decode_json_string_raw(&key));
                } else if let Some(key) = pending.take()
                    && let Some(section) = dependency_section(&stack)
                {
                    let rel_start = index + 1;
                    let rel_end = end - 1;
                    if let Some(raw) = content.get(rel_start..rel_end)
                        && is_npm_registry_req(raw)
                    {
                        found.push(ManifestDep {
                            name: key,
                            section: section.to_owned(),
                            version_req: raw.to_owned(),
                            inner: rel_start..rel_end,
                        });
                    }
                }
                index = end;
            }
            other => index += utf8_width(other),
        }
    }
    found
}

fn decode_json_string_raw(raw: &str) -> String {
    parse_json_string(format!("\"{raw}\"").as_bytes(), 0)
        .map(|(_, decoded)| decoded)
        .unwrap_or_else(|| raw.to_owned())
}

fn dependency_section(stack: &[JsonFrame]) -> Option<&'static str> {
    if stack.len() != 2 {
        return None;
    }
    let JsonFrame::Object { key: Some(key) } = &stack[1] else {
        return None;
    };
    match key.as_str() {
        "dependencies" => Some("dependencies"),
        "devDependencies" => Some("devDependencies"),
        _ => None,
    }
}

fn is_npm_registry_req(req: &str) -> bool {
    let lower = req.trim().to_ascii_lowercase();
    if lower.is_empty() {
        return false;
    }
    !(lower.starts_with("workspace:")
        || lower.starts_with("file:")
        || lower.starts_with("git+")
        || lower.starts_with("link:"))
}

fn peek_non_ws(bytes: &[u8], mut index: usize) -> Option<u8> {
    while index < bytes.len() && matches!(bytes[index], b' ' | b'\t' | b'\n' | b'\r') {
        index += 1;
    }
    bytes.get(index).copied()
}

fn parse_json_string(bytes: &[u8], start: usize) -> Option<(usize, String)> {
    if bytes.get(start) != Some(&b'"') {
        return None;
    }
    let mut index = start + 1;
    let mut out = String::new();
    while index < bytes.len() {
        match bytes[index] {
            b'\\' => {
                let escaped = *bytes.get(index + 1)?;
                match escaped {
                    b'"' | b'\\' | b'/' => out.push(escaped as char),
                    b'b' => out.push('\u{0008}'),
                    b'f' => out.push('\u{000c}'),
                    b'n' => out.push('\n'),
                    b'r' => out.push('\r'),
                    b't' => out.push('\t'),
                    b'u' => {
                        if index + 6 > bytes.len() {
                            return None;
                        }
                        let hex = std::str::from_utf8(&bytes[index + 2..index + 6]).ok()?;
                        let code = u32::from_str_radix(hex, 16).ok()?;
                        out.push(char::from_u32(code).unwrap_or('\u{FFFD}'));
                        index += 6;
                        continue;
                    }
                    _ => return None,
                }
                index += 2;
            }
            b'"' => return Some((index + 1, out)),
            other => {
                let width = utf8_width(other);
                if index + width > bytes.len() {
                    return None;
                }
                out.push_str(std::str::from_utf8(&bytes[index..index + width]).ok()?);
                index += width;
            }
        }
    }
    None
}
