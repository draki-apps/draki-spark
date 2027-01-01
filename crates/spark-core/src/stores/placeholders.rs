//! Interactive `${1:Default}` / `$1` / `$0` snippet placeholders.

use std::collections::{BTreeMap, HashMap};

use serde::{Deserialize, Serialize};

use super::clock::{current_clock, uuid_v4};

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
/// `$0` / `${0}` and escaped `\$` do not count.
pub fn has_snippet_placeholders(body: &str) -> bool {
    !parse_snippet_placeholders(body).is_empty()
}

/// Renders a snippet body.
///
/// Placeholder values override defaults. Missing indexes fall back to the
/// default written in the template. `$0` / `${0}` are removed, `\$` becomes
/// `$`, and `{date}` / `{time}` / `{datetime}` / `{clipboard}` / `{uuid}` expand.
pub fn render_snippet_with_values(
    body: &str,
    values: &HashMap<u32, String>,
    clipboard: Option<&str>,
) -> String {
    let clock = current_clock();
    let substituted = substitute_placeholders(body, values);
    expand_tokens(
        &substituted,
        &clock.date,
        &clock.time,
        &clock.datetime,
        &uuid_v4(),
    )
    .replace("{clipboard}", clipboard.unwrap_or(""))
}

pub(super) fn expand_tokens(
    body: &str,
    date: &str,
    time: &str,
    datetime: &str,
    uuid: &str,
) -> String {
    body.replace("{datetime}", datetime)
        .replace("{date}", date)
        .replace("{time}", time)
        .replace("{uuid}", uuid)
}

fn substitute_placeholders(body: &str, values: &HashMap<u32, String>) -> String {
    let mut rendered = String::with_capacity(body.len());
    for piece in template_pieces(body) {
        match piece {
            TemplatePiece::Text(text) => rendered.push_str(text),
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
                    rendered.push_str(&unescape_dollars(default_text));
                }
            }
        }
    }
    rendered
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
mod tests {
    use super::*;

    #[test]
    fn expands_placeholders_without_eating_datetime() {
        let expanded = expand_tokens(
            "{datetime} {date} {time} {uuid}",
            "2023-11-14",
            "22:13:20",
            "2023-11-14 22:13:20",
            "11111111-1111-4111-8111-111111111111",
        );
        assert_eq!(
            expanded,
            "2023-11-14 22:13:20 2023-11-14 22:13:20 11111111-1111-4111-8111-111111111111"
        );
    }

    #[test]
    fn parses_sorts_and_dedupes_interactive_placeholders() {
        let placeholders = parse_snippet_placeholders(
            r"Hello ${1:Name}, welcome back ${1:Other} $2 ${3} ${0:cursor} $0 \$1",
        );
        assert_eq!(
            placeholders,
            vec![
                SnippetPlaceholder {
                    index: 1,
                    label: "Name".to_owned(),
                    default_value: "Name".to_owned(),
                },
                SnippetPlaceholder {
                    index: 2,
                    label: "Field 2".to_owned(),
                    default_value: String::new(),
                },
                SnippetPlaceholder {
                    index: 3,
                    label: "Field 3".to_owned(),
                    default_value: String::new(),
                },
            ]
        );
        let upgraded = parse_snippet_placeholders("$1 then ${1:Later} and ${10:Ten}");
        assert_eq!(upgraded[0].default_value, "Later");
        assert_eq!(upgraded[1].index, 10);
        assert!(!has_snippet_placeholders("plain {date} $0 ${0}"));
        assert!(!has_snippet_placeholders(r"cost \$1"));
        assert!(has_snippet_placeholders("${2}"));
        assert!(has_snippet_placeholders("$1"));
    }

    #[test]
    fn renders_values_defaults_cursor_escapes_and_live_tokens() {
        let mut values = HashMap::new();
        values.insert(1, "Ada".to_owned());
        let rendered = render_snippet_with_values(
            r"Hello ${1:Name}, welcome back ${1:Name}!$0 {clipboard} {date} \$",
            &values,
            Some("pb"),
        );
        assert!(
            rendered.starts_with("Hello Ada, welcome back Ada! pb "),
            "{rendered}"
        );
        assert!(rendered.ends_with(" $"), "{rendered}");
        assert!(!rendered.contains("$0"), "{rendered}");
        assert!(!rendered.contains("{clipboard}"), "{rendered}");
        assert!(!rendered.contains("{date}"), "{rendered}");
        let date = rendered.trim_end().rsplit(' ').nth(1).unwrap_or("");
        assert_eq!(date.len(), 10, "{rendered}");
        assert_eq!(date.as_bytes()[4], b'-');
        assert_eq!(
            render_snippet_with_values("${1:A} ${1:B} $2", &HashMap::new(), None),
            "A B "
        );
        assert_eq!(
            render_snippet_with_values(
                "${1:A} ${1:B}",
                &HashMap::from([(1, "A".to_owned())]),
                None
            ),
            "A A"
        );
        assert_eq!(
            render_snippet_with_values("[{clipboard}]", &HashMap::new(), None),
            "[]"
        );
        assert_eq!(
            render_snippet_with_values(r"\$1", &HashMap::new(), None),
            "$1"
        );
    }
}
