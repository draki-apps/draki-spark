//! Snippet placeholder parsing and expansion.

use std::collections::{BTreeMap, HashMap};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SnippetPlaceholder {
    pub index: u32,
    pub label: String,
    pub default_value: String,
}

enum Piece<'a> {
    Text(&'a str),
    Dollar,
    Stop { index: u32, default_text: &'a str },
}

pub fn parse_placeholders(body: &str) -> Vec<SnippetPlaceholder> {
    let mut found = BTreeMap::<u32, SnippetPlaceholder>::new();
    for piece in pieces(body) {
        let Piece::Stop {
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

pub fn has_placeholders(body: &str) -> bool {
    !parse_placeholders(body).is_empty()
}

pub fn render(body: &str, values: &HashMap<u32, String>, date: &str, time: &str) -> String {
    let mut rendered = String::new();
    for piece in pieces(body) {
        match piece {
            Piece::Text(text) => rendered.push_str(text),
            Piece::Dollar => rendered.push('$'),
            Piece::Stop {
                index,
                default_text,
            } => {
                if index == 0 {
                    continue;
                }
                let fallback = unescape_dollars(default_text);
                rendered.push_str(values.get(&index).unwrap_or(&fallback));
            }
        }
    }
    rendered
        .replace("{datetime}", &format!("{date} {time}"))
        .replace("{date}", date)
        .replace("{time}", time)
}

fn pieces(body: &str) -> Vec<Piece<'_>> {
    let mut out = Vec::new();
    let bytes = body.as_bytes();
    let mut index = 0;
    let mut text_at = 0;
    while index < bytes.len() {
        if bytes[index] != b'$' {
            index += 1;
            continue;
        }
        if index + 1 < bytes.len() && bytes[index + 1] == b'$' {
            push_text(body, text_at, index, &mut out);
            out.push(Piece::Dollar);
            index += 2;
            text_at = index;
            continue;
        }
        if let Some((end, stop_index, default_range)) = parse_stop(body, index) {
            push_text(body, text_at, index, &mut out);
            out.push(Piece::Stop {
                index: stop_index,
                default_text: &body[default_range],
            });
            index = end;
            text_at = end;
            continue;
        }
        index += 1;
    }
    push_text(body, text_at, body.len(), &mut out);
    out
}

fn push_text<'a>(body: &'a str, start: usize, end: usize, out: &mut Vec<Piece<'a>>) {
    if start < end {
        out.push(Piece::Text(&body[start..end]));
    }
}

fn parse_stop(body: &str, dollar_at: usize) -> Option<(usize, u32, std::ops::Range<usize>)> {
    let bytes = body.as_bytes();
    let next = *bytes.get(dollar_at + 1)?;
    if next == b'{' {
        return parse_braced(body, dollar_at + 2);
    }
    let (end, index) = parse_number(bytes, dollar_at + 1)?;
    Some((end, index, end..end))
}

fn parse_braced(body: &str, start: usize) -> Option<(usize, u32, std::ops::Range<usize>)> {
    let bytes = body.as_bytes();
    let (after, index) = parse_number(bytes, start)?;
    if bytes.get(after) == Some(&b'}') {
        return Some((after + 1, index, after..after));
    }
    if bytes.get(after) != Some(&b':') {
        return None;
    }
    let mut cursor = after + 1;
    while cursor < bytes.len() && bytes[cursor] != b'}' {
        cursor += 1;
    }
    (*bytes.get(cursor)? == b'}').then_some((cursor + 1, index, after + 1..cursor))
}

fn parse_number(bytes: &[u8], start: usize) -> Option<(usize, u32)> {
    let mut index = start;
    let mut value = 0_u32;
    let mut seen = false;
    while index < bytes.len() && bytes[index].is_ascii_digit() {
        seen = true;
        value = value
            .saturating_mul(10)
            .saturating_add(u32::from(bytes[index] - b'0'));
        index += 1;
    }
    seen.then_some((index, value))
}

fn unescape_dollars(text: &str) -> String {
    text.replace("$$", "$")
}
