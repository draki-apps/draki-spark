//! Text normalization for clipped Markdown.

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

pub(super) fn is_javascript_href(href: &str) -> bool {
    href.trim()
        .trim_start_matches(|ch: char| ch.is_control())
        .to_ascii_lowercase()
        .starts_with("javascript:")
}

pub(super) fn finalize_markdown(text: &str) -> String {
    let mut collapsed = String::with_capacity(text.len());
    let mut newlines = 0_usize;
    for ch in text.chars() {
        if ch == '\r' {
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
        if ch.is_whitespace() {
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
        out.push_str(&rest[..index]);
        rest = &rest[index..];
        if let Some((ch, size)) = decode_entity(rest) {
            out.push(ch);
            rest = &rest[size..];
        } else {
            out.push('&');
            rest = &rest[1..];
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
    ];
    NAMED.iter().find_map(|(name, ch)| {
        (input.len() >= name.len() && input[..name.len()].eq_ignore_ascii_case(name))
            .then_some((*ch, name.len()))
    })
}

fn decode_numeric(rest: &str) -> Option<(char, usize)> {
    let hex = rest.starts_with(['x', 'X']);
    let digits = if hex { &rest[1..] } else { rest };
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
    if len == 0 || !digits[len..].starts_with(';') {
        return None;
    }
    let code = if hex {
        u32::from_str_radix(&digits[..len], 16).ok()?
    } else {
        digits[..len].parse::<u32>().ok()?
    };
    let mut ch = char::from_u32(code)?;
    if ch == '\u{00a0}' {
        ch = ' ';
    }
    let size = usize::from(hex) + len + 1;
    Some((ch, size))
}
