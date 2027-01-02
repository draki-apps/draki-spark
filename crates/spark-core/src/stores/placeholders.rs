//! Interactive `${1:Default}` / `$1` / `$0` snippet placeholders.

use std::collections::{BTreeMap, HashMap};

use serde::{Deserialize, Serialize};

use super::clock::{ClockParts, current_clock, uuid_v4};

/// One interactive tab stop parsed from a snippet body.
///
/// Index `0` is the final cursor marker and is never returned.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SnippetPlaceholder {
    pub index: u32,
    pub label: String,
    pub default_value: String,
}

/// Numbered placeholders in ascending index order.
///
/// Repeated indexes collapse to one field. The first non-empty default becomes
/// both `default_value` and `label`; an empty stop is labeled `Field N`.
pub fn parse_snippet_placeholders(body: &str) -> Vec<SnippetPlaceholder> {
    let mut found = BTreeMap::<u32, SnippetPlaceholder>::new();
    for piece in template_pieces(body) {
        let TemplatePiece::Stop {
            index,
            default_text,
        } = piece
        else {
            continue;
        };
        if index == 0 {
            continue;
        }
        let default_value = unescape_dollars(default_text);
        let label = if default_value.is_empty() {
            format!("Field {index}")
        } else {
            default_value.clone()
        };
        match found.get_mut(&index) {
            Some(existing) if existing.default_value.is_empty() && !default_value.is_empty() => {
                existing.default_value = default_value;
                existing.label = label;
            }
            Some(_) => {}
            None => {
                found.insert(
                    index,
                    SnippetPlaceholder {
                        index,
                        label,
                        default_value,
                    },
                );
            }
        }
    }
    found.into_values().collect()
}

/// True when the body has at least one interactive placeholder (`$1`, `${2}`, `${1:Name}`).
///
/// `$0` / `${0}` and escaped `\$` do not count. Performs zero heap allocations.
pub fn has_snippet_placeholders(body: &str) -> bool {
    let bytes = body.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'\\' && index + 1 < bytes.len() && bytes[index + 1] == b'$' {
            index += 2;
            continue;
        }
        if bytes[index] == b'$'
            && let Some((next, stop, _)) = parse_tabstop(body, index)
        {
            if stop != 0 {
                return true;
            }
            index = next;
            continue;
        }
        index += 1;
    }
    false
}

/// Renders a snippet body in a single pass without re-expanding user values or clipboard text.
///
/// Placeholder values override defaults. Missing indexes fall back to the
/// default written in the template. `$0` / `${0}` are removed, `\$` becomes
/// `$`, and `{date}` / `{time}` / `{datetime}` / `{clipboard}` / `{uuid}` expand.
pub fn render_snippet_with_values(
    body: &str,
    values: &HashMap<u32, String>,
    clipboard: Option<&str>,
) -> String {
    let needs_clock =
        body.contains("{date}") || body.contains("{time}") || body.contains("{datetime}");
    let clock: Option<ClockParts> = needs_clock.then(current_clock);
    let generated_uuid: Option<String> = body.contains("{uuid}").then(uuid_v4);
    let clip = clipboard.unwrap_or("");

    let mut rendered = String::with_capacity(body.len());
    for piece in template_pieces(body) {
        match piece {
            TemplatePiece::Text(text) => push_expanded_text(
                &mut rendered,
                text,
                clock.as_ref(),
                generated_uuid.as_deref(),
                clip,
            ),
            TemplatePiece::Dollar => rendered.push('$'),
            TemplatePiece::Stop {
                index,
                default_text,
            } => {
                if index == 0 {
                    continue;
                }
                if let Some(value) = values.get(&index) {
                    rendered.push_str(value);
                } else {
                    let default_val = unescape_dollars(default_text);
                    push_expanded_text(
                        &mut rendered,
                        &default_val,
                        clock.as_ref(),
                        generated_uuid.as_deref(),
                        clip,
                    );
                }
            }
        }
    }
    rendered
}

#[cfg(test)]
pub(super) fn expand_tokens(
    body: &str,
    date: &str,
    time: &str,
    datetime: &str,
    uuid: &str,
) -> String {
    let clock = ClockParts {
        date: date.to_owned(),
        time: time.to_owned(),
        datetime: datetime.to_owned(),
    };
    let mut out = String::with_capacity(body.len());
    push_expanded_text(&mut out, body, Some(&clock), Some(uuid), "{clipboard}");
    out
}

fn push_expanded_text(
    out: &mut String,
    mut rest: &str,
    clock: Option<&ClockParts>,
    uuid: Option<&str>,
    clipboard: &str,
) {
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let after = &rest[open..];
        if let Some(tail) = after.strip_prefix("{datetime}") {
            out.push_str(clock.map_or("", |c| c.datetime.as_str()));
            rest = tail;
        } else if let Some(tail) = after.strip_prefix("{date}") {
            out.push_str(clock.map_or("", |c| c.date.as_str()));
            rest = tail;
        } else if let Some(tail) = after.strip_prefix("{time}") {
            out.push_str(clock.map_or("", |c| c.time.as_str()));
            rest = tail;
        } else if let Some(tail) = after.strip_prefix("{uuid}") {
            out.push_str(uuid.unwrap_or(""));
            rest = tail;
        } else if let Some(tail) = after.strip_prefix("{clipboard}") {
            out.push_str(clipboard);
            rest = tail;
        } else {
            out.push('{');
            rest = &after[1..];
        }
    }
    out.push_str(rest);
}

enum TemplatePiece<'a> {
    Text(&'a str),
    Dollar,
    Stop { index: u32, default_text: &'a str },
}

fn template_pieces(body: &str) -> Vec<TemplatePiece<'_>> {
    let bytes = body.as_bytes();
    let mut pieces = Vec::new();
    let mut index = 0;
    let mut text_start = 0;
    while index < bytes.len() {
        if bytes[index] == b'\\' && index + 1 < bytes.len() && bytes[index + 1] == b'$' {
            if text_start < index {
                pieces.push(TemplatePiece::Text(&body[text_start..index]));
            }
            pieces.push(TemplatePiece::Dollar);
            index += 2;
            text_start = index;
            continue;
        }
        if bytes[index] == b'$'
            && let Some((next, stop, default_range)) = parse_tabstop(body, index)
        {
            if text_start < index {
                pieces.push(TemplatePiece::Text(&body[text_start..index]));
            }
            pieces.push(TemplatePiece::Stop {
                index: stop,
                default_text: &body[default_range],
            });
            index = next;
            text_start = index;
            continue;
        }
        index += 1;
    }
    if text_start < body.len() {
        pieces.push(TemplatePiece::Text(&body[text_start..]));
    }
    pieces
}

fn parse_tabstop(body: &str, dollar_at: usize) -> Option<(usize, u32, std::ops::Range<usize>)> {
    let bytes = body.as_bytes();
    let next = dollar_at + 1;
    if next >= bytes.len() {
        return None;
    }
    if bytes[next] == b'{' {
        return parse_braced_tabstop(body, dollar_at);
    }
    let (end, index) = parse_tabstop_number(bytes, next)?;
    Some((end, index, end..end))
}

fn parse_braced_tabstop(
    body: &str,
    dollar_at: usize,
) -> Option<(usize, u32, std::ops::Range<usize>)> {
    let bytes = body.as_bytes();
    let number_at = dollar_at + 2;
    let (mut cursor, index) = parse_tabstop_number(bytes, number_at)?;
    if cursor >= bytes.len() {
        return None;
    }
    if bytes[cursor] == b'}' {
        return Some((cursor + 1, index, cursor..cursor));
    }
    if bytes[cursor] != b':' {
        return None;
    }
    cursor += 1;
    let default_start = cursor;
    let mut depth = 1usize;
    while cursor < bytes.len() {
        if bytes[cursor] == b'\\' && cursor + 1 < bytes.len() && bytes[cursor + 1] == b'$' {
            cursor += 2;
            continue;
        }
        if bytes[cursor] == b'{' {
            depth += 1;
        } else if bytes[cursor] == b'}' {
            depth -= 1;
            if depth == 0 {
                return Some((cursor + 1, index, default_start..cursor));
            }
        }
        cursor += 1;
    }
    None
}

fn parse_tabstop_number(bytes: &[u8], start: usize) -> Option<(usize, u32)> {
    if start >= bytes.len() || !bytes[start].is_ascii_digit() {
        return None;
    }
    let mut cursor = start;
    let mut index = 0u32;
    while cursor < bytes.len() && bytes[cursor].is_ascii_digit() {
        let digit = u32::from(bytes[cursor] - b'0');
        index = index.checked_mul(10)?.checked_add(digit)?;
        cursor += 1;
    }
    Some((cursor, index))
}

fn unescape_dollars(text: &str) -> String {
    if !text.contains("\\$") {
        return text.to_owned();
    }
    let mut rendered = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(found) = rest.find("\\$") {
        rendered.push_str(&rest[..found]);
        rendered.push('$');
        rest = &rest[found + 2..];
    }
    rendered.push_str(rest);
    rendered
}

#[cfg(test)]
#[path = "tests_placeholders.rs"]
mod tests;
