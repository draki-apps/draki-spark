//! Cargo dependency table scanning.

use std::ops::Range;

use super::manifest::SrcLine;
use super::toml_lex::{parse_toml_string, quoted_inner, skip_ascii_ws, utf8_width};

pub(super) fn scan_table_line(
    line: SrcLine<'_>,
    depth: &mut i32,
    skip: &mut bool,
    version: &mut Option<(Range<usize>, String)>,
) {
    let bytes = line.text.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b' ' | b'\t' | b',' => index += 1,
            b'#' => break,
            b'{' => {
                *depth += 1;
                index += 1;
            }
            b'}' => {
                *depth -= 1;
                index += 1;
            }
            b'[' => index = skip_brackets(bytes, index),
            b'"' | b'\'' => {
                if *depth == 1
                    && let Some(next) = take_table_key(line, index, skip, version)
                    && next > index
                {
                    index = next;
                    continue;
                }
                index = match parse_toml_string(bytes, index) {
                    Some((next, _)) if next > index => next,
                    _ => index + 1,
                };
            }
            _ => {
                if *depth == 1
                    && let Some(next) = take_table_key(line, index, skip, version)
                    && next > index
                {
                    index = next;
                    continue;
                }
                index += utf8_width(bytes[index]);
            }
        }
    }
}

fn take_table_key(
    line: SrcLine<'_>,
    index: usize,
    skip: &mut bool,
    version: &mut Option<(Range<usize>, String)>,
) -> Option<usize> {
    let bytes = line.text.as_bytes();
    let (key, after_key) = read_bare_or_quoted_key(bytes, index)?;
    let mut cursor = skip_ascii_ws(bytes, after_key);
    if bytes.get(cursor) != Some(&b'=') {
        return None;
    }
    cursor = skip_ascii_ws(bytes, cursor + 1);
    match key.as_str() {
        "path" | "git" => *skip = true,
        "workspace" => {
            if bytes
                .get(cursor..)
                .is_some_and(|rest| rest.starts_with(b"true"))
            {
                *skip = true;
            }
        }
        "version" if version.is_none() => {
            if matches!(bytes.get(cursor), Some(b'"' | b'\''))
                && let Some((end, _)) = parse_toml_string(bytes, cursor)
            {
                if let Some((rel_start, rel_end)) = quoted_inner(bytes, cursor, end)
                    && let Some(raw) = line.text.get(rel_start..rel_end)
                {
                    *version = Some(((line.abs + rel_start)..(line.abs + rel_end), raw.to_owned()));
                }
                if end > index {
                    return Some(end);
                }
            }
        }
        _ => {}
    }
    (cursor > index).then_some(cursor)
}

pub(super) fn structural_brace_delta(line: &str) -> i32 {
    let bytes = line.as_bytes();
    let mut index = 0;
    let mut delta = 0i32;
    while index < bytes.len() {
        match bytes[index] {
            b'"' | b'\'' => match parse_toml_string(bytes, index) {
                Some((next, _)) if next > index => index = next,
                _ => break,
            },
            b'#' => break,
            b'{' => {
                delta += 1;
                index += 1;
            }
            b'}' => {
                delta -= 1;
                index += 1;
            }
            other => index += utf8_width(other),
        }
    }
    delta
}

pub(super) fn strip_toml_comment(line: &str) -> &str {
    let bytes = line.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'"' | b'\'' => match parse_toml_string(bytes, index) {
                Some((next, _)) if next > index => index = next,
                _ => return line,
            },
            b'#' => return &line[..index],
            other => index += utf8_width(other),
        }
    }
    line
}

fn skip_brackets(bytes: &[u8], start: usize) -> usize {
    if bytes.get(start) != Some(&b'[') {
        return (start + 1).min(bytes.len());
    }
    let mut depth = 0i32;
    let mut index = start;
    while index < bytes.len() {
        match bytes[index] {
            b'"' | b'\'' => match parse_toml_string(bytes, index) {
                Some((next, _)) if next > index => index = next,
                _ => index += 1,
            },
            b'[' => {
                depth += 1;
                index += 1;
            }
            b']' => {
                depth -= 1;
                index += 1;
                if depth == 0 {
                    return index;
                }
            }
            other => index += utf8_width(other),
        }
    }
    bytes.len()
}

pub(super) fn read_bare_or_quoted_key(bytes: &[u8], index: usize) -> Option<(String, usize)> {
    if index >= bytes.len() {
        return None;
    }
    if bytes[index] == b'"' || bytes[index] == b'\'' {
        let (next, decoded) = parse_toml_string(bytes, index)?;
        if decoded.is_empty() {
            return None;
        }
        return Some((decoded, next));
    }
    if !is_key_byte(bytes[index]) {
        return None;
    }
    let start = index;
    let mut end = index + 1;
    while end < bytes.len() && is_key_byte(bytes[end]) {
        end += 1;
    }
    let name = std::str::from_utf8(&bytes[start..end]).ok()?.to_owned();
    Some((name, end))
}

fn is_key_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-'
}
