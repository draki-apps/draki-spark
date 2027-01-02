//! HTML tag scanner.

use super::markdown::RawTag;

pub(super) fn parse_tag(input: &str) -> Option<(RawTag, usize)> {
    let bytes = input.as_bytes();
    if !input.starts_with('<') {
        return None;
    }
    let mut index = 1;
    if bytes.get(index) == Some(&b'/') {
        index += 1;
        let name = read_name(input, &mut index)?;
        let end = skip_until_gt(input, index)?;
        return Some((RawTag::End(name), end));
    }
    let name = read_name(input, &mut index)?;
    let mut attrs = Vec::new();
    let mut self_closing = false;
    loop {
        index = skip_ws(input, index);
        match bytes.get(index)? {
            b'>' => {
                index += 1;
                break;
            }
            b'/' => {
                self_closing = true;
                index += 1;
            }
            byte if byte.is_ascii_alphabetic() => {
                let (key, value, next) = read_attr(input, index)?;
                attrs.push((key, value));
                index = next;
            }
            _ => return None,
        }
    }
    Some((
        RawTag::Start {
            name,
            attrs,
            self_closing,
        },
        index,
    ))
}

fn read_name(input: &str, index: &mut usize) -> Option<String> {
    let bytes = input.as_bytes();
    if *index >= bytes.len() || !bytes[*index].is_ascii_alphabetic() {
        return None;
    }
    let start = *index;
    *index += 1;
    while *index < bytes.len() && is_name_byte(bytes[*index]) {
        *index += 1;
    }
    Some(input.get(start..*index)?.to_ascii_lowercase())
}

pub(super) fn is_name_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b':' | b'_')
}

fn read_attr(input: &str, mut index: usize) -> Option<(String, String, usize)> {
    let key = read_name(input, &mut index)?;
    let bytes = input.as_bytes();
    index = skip_ws(input, index);
    if bytes.get(index) != Some(&b'=') {
        return Some((key, String::new(), index));
    }
    index += 1;
    index = skip_ws(input, index);
    let (value, next) = match bytes.get(index)? {
        b'"' => read_quoted(input, index + 1, b'"')?,
        b'\'' => read_quoted(input, index + 1, b'\'')?,
        _ => read_unquoted(input, index)?,
    };
    Some((key, value, next))
}

fn read_quoted(input: &str, mut index: usize, quote: u8) -> Option<(String, usize)> {
    let bytes = input.as_bytes();
    let start = index;
    while index < bytes.len() && bytes[index] != quote {
        index += 1;
    }
    if index >= bytes.len() {
        return None;
    }
    Some((input.get(start..index)?.to_owned(), index + 1))
}

fn read_unquoted(input: &str, mut index: usize) -> Option<(String, usize)> {
    let bytes = input.as_bytes();
    let start = index;
    while index < bytes.len()
        && !matches!(
            bytes[index],
            b'>' | b'/' | b' ' | b'\t' | b'\n' | b'\r' | 0x0c
        )
    {
        index += 1;
    }
    if start == index {
        return None;
    }
    Some((input.get(start..index)?.to_owned(), index))
}

fn skip_ws(input: &str, mut index: usize) -> usize {
    let bytes = input.as_bytes();
    while index < bytes.len() && bytes[index].is_ascii_whitespace() {
        index += 1;
    }
    index
}

fn skip_until_gt(input: &str, mut index: usize) -> Option<usize> {
    let bytes = input.as_bytes();
    while index < bytes.len() && bytes[index] != b'>' {
        index += 1;
    }
    (index < bytes.len()).then_some(index + 1)
}

pub(super) fn is_void(name: &str) -> bool {
    matches!(
        name,
        "area"
            | "base"
            | "br"
            | "col"
            | "embed"
            | "hr"
            | "img"
            | "input"
            | "link"
            | "meta"
            | "param"
            | "source"
            | "track"
            | "wbr"
    )
}

pub(super) fn is_dropped(name: &str) -> bool {
    matches!(
        name,
        "script"
            | "style"
            | "noscript"
            | "svg"
            | "nav"
            | "footer"
            | "aside"
            | "head"
            | "template"
            | "iframe"
            | "canvas"
            | "object"
    )
}

pub(super) fn is_block_tag(name: &str) -> bool {
    matches!(
        name,
        "p" | "div"
            | "section"
            | "article"
            | "main"
            | "header"
            | "figure"
            | "ul"
            | "ol"
            | "li"
            | "pre"
            | "blockquote"
            | "table"
            | "thead"
            | "tbody"
            | "tr"
            | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
            | "hr"
    )
}
