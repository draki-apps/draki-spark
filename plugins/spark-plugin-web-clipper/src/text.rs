//! Text normalization, entity decoding, and URL/title sanitization for clipped Markdown.

use super::clean::clean_url;
use super::markdown::Node;
use super::scan::is_block_tag;

pub(super) fn heading_level(name: &str) -> Option<usize> {
    let rest = name.strip_prefix('h')?;
    let level = rest.parse::<usize>().ok()?;
    (1..=6).contains(&level).then_some(level)
}

pub(super) fn contains_block(nodes: &[Node]) -> bool {
    let mut stack: Vec<&Node> = nodes.iter().collect();
    let mut seen = 0_usize;
    while let Some(node) = stack.pop() {
        seen += 1;
        if seen > 10_000 {
            return true;
        }
        if let Node::Element { name, children, .. } = node {
            if is_block_tag(name) {
                return true;
            }
            stack.extend(children.iter());
        }
    }
    false
}

pub(super) fn attr<'a>(attrs: &'a [(String, String)], name: &str) -> Option<&'a str> {
    attrs
        .iter()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.as_str())
}

pub(super) fn is_dangerous_href(href: &str) -> bool {
    let stripped: String = href
        .chars()
        .filter(|ch| !ch.is_control() && !ch.is_whitespace())
        .collect();
    let lower = stripped.to_ascii_lowercase();
    lower.starts_with("javascript:")
        || lower.starts_with("vbscript:")
        || lower.starts_with("data:")
        || lower.starts_with("file:")
        || lower.starts_with("blob:")
}

pub(super) fn sanitize_markdown_href(raw: &str) -> Option<String> {
    let decoded = decode_entities(raw);
    let trimmed = decoded.trim();
    if trimmed.is_empty() || is_dangerous_href(trimmed) {
        return None;
    }
    let normalized = clean_url(trimmed).map_or_else(|| trimmed.to_owned(), |c| c.cleaned);
    let mut safe = String::with_capacity(normalized.len());
    for ch in normalized.chars() {
        if ch.is_control() || matches!(ch, '\u{2028}' | '\u{2029}') {
            continue;
        }
        match ch {
            ' ' => safe.push_str("%20"),
            '(' => safe.push_str("%28"),
            ')' => safe.push_str("%29"),
            _ => safe.push(ch),
        }
    }
    (!safe.is_empty()).then_some(safe)
}

pub(super) fn escape_link_label(label: &str) -> String {
    let mut out = String::with_capacity(label.len());
    for ch in label.chars() {
        if matches!(ch, '[' | ']') {
            out.push('\\');
        }
        out.push(ch);
    }
    out
}

pub(super) fn sanitize_title(raw: &str, max_chars: usize) -> String {
    let cleaned: String = raw
        .chars()
        .map(|ch| {
            if ch.is_control() || matches!(ch, '\u{2028}' | '\u{2029}') {
                ' '
            } else {
                ch
            }
        })
        .collect();
    let collapsed = collapse_ws(&cleaned);
    truncate_chars(&collapsed, max_chars)
}

pub(crate) fn truncate_chars(text: &str, max_chars: usize) -> String {
    if max_chars == 0 {
        return String::new();
    }
    if text.chars().count() <= max_chars {
        return text.to_owned();
    }
    let mut out: String = text.chars().take(max_chars.saturating_sub(1)).collect();
    out.push('…');
    out
}

pub(super) fn finalize_markdown(text: &str) -> String {
    let mut collapsed = String::with_capacity(text.len());
    let mut newlines = 0_usize;
    for ch in text.chars() {
        if ch == '\r' || (ch.is_control() && !matches!(ch, '\n' | '\t')) {
            continue;
        }
        if ch == '\n' {
            newlines += 1;
            if newlines <= 2 {
                collapsed.push('\n');
            }
        } else {
            newlines = 0;
            collapsed.push(ch);
        }
    }
    collapsed.trim().to_owned()
}

pub(super) fn collapse_ws(text: &str) -> String {
    let mut out = String::new();
    let mut pending = false;
    for ch in text.chars() {
        if ch.is_whitespace() || ch.is_control() {
            pending = true;
            continue;
        }
        if pending && !out.is_empty() {
            out.push(' ');
        }
        pending = false;
        out.push(ch);
    }
    out
}

pub(super) fn decode_entities(input: &str) -> String {
    if !input.contains('&') {
        return input.to_owned();
    }
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(index) = rest.find('&') {
        if let Some(prefix) = rest.get(..index) {
            out.push_str(prefix);
        }
        let Some(after_amp) = rest.get(index..) else {
            break;
        };
        rest = after_amp;
        if let Some((ch, size)) = decode_entity(rest)
            && let Some(tail) = rest.get(size..)
        {
            out.push(ch);
            rest = tail;
        } else {
            out.push('&');
            rest = rest.get(1..).unwrap_or("");
        }
    }
    out.push_str(rest);
    out
}

fn decode_entity(input: &str) -> Option<(char, usize)> {
    if let Some(rest) = input.strip_prefix("&#") {
        return decode_numeric(rest).map(|(ch, size)| (ch, size + 2));
    }
    const NAMED: &[(&str, char)] = &[
        ("&amp;", '&'),
        ("&lt;", '<'),
        ("&gt;", '>'),
        ("&quot;", '"'),
        ("&apos;", '\''),
        ("&nbsp;", ' '),
        ("&mdash;", '—'),
        ("&ndash;", '–'),
        ("&hellip;", '…'),
        ("&ldquo;", '“'),
        ("&rdquo;", '”'),
        ("&lsquo;", '‘'),
        ("&rsquo;", '’'),
        ("&bull;", '•'),
        ("&copy;", '©'),
    ];
    let bytes = input.as_bytes();
    NAMED.iter().find_map(|(name, ch)| {
        bytes
            .get(..name.len())
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case(name.as_bytes()))
            .then_some((*ch, name.len()))
    })
}

fn decode_numeric(rest: &str) -> Option<(char, usize)> {
    let hex = rest.starts_with(['x', 'X']);
    let digits = if hex { rest.get(1..)? } else { rest };
    let mut len = 0_usize;
    for ch in digits.chars() {
        let ok = if hex {
            ch.is_ascii_hexdigit()
        } else {
            ch.is_ascii_digit()
        };
        if !ok {
            break;
        }
        len += ch.len_utf8();
        if len > 6 {
            return None;
        }
    }
    if len == 0 || !digits.get(len..)?.starts_with(';') {
        return None;
    }
    let slice = digits.get(..len)?;
    let code = if hex {
        u32::from_str_radix(slice, 16).ok()?
    } else {
        slice.parse::<u32>().ok()?
    };
    let mut ch = char::from_u32(code)?;
    if ch == '\u{00a0}' || ch.is_control() {
        ch = ' ';
    }
    let size = usize::from(hex) + len + 1;
    Some((ch, size))
}
