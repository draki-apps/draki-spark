//! Small TOML string and key readers for manifests.

pub(super) fn parse_toml_string(bytes: &[u8], start: usize) -> Option<(usize, String)> {
    let quote = *bytes.get(start)?;
    if quote != b'"' && quote != b'\'' {
        return None;
    }
    let triple = bytes.get(start + 1) == Some(&quote) && bytes.get(start + 2) == Some(&quote);
    if triple {
        let mut index = start + 3;
        let mut out = String::new();
        while index + 2 < bytes.len() {
            if bytes[index] == quote && bytes[index + 1] == quote && bytes[index + 2] == quote {
                return Some((index + 3, out));
            }
            let width = utf8_width(bytes[index]);
            if index + width > bytes.len() {
                return None;
            }
            out.push_str(std::str::from_utf8(&bytes[index..index + width]).ok()?);
            index += width;
        }
        return None;
    }
    let mut index = start + 1;
    let mut out = String::new();
    while index < bytes.len() {
        if bytes[index] == quote {
            return Some((index + 1, out));
        }
        if quote == b'"' && bytes[index] == b'\\' {
            let escaped = *bytes.get(index + 1)?;
            match escaped {
                b'n' => out.push('\n'),
                b't' => out.push('\t'),
                b'r' => out.push('\r'),
                b'\\' => out.push('\\'),
                b'"' => out.push('"'),
                other => out.push(other as char),
            }
            index += 2;
            continue;
        }
        let width = utf8_width(bytes[index]);
        if index + width > bytes.len() {
            return None;
        }
        out.push_str(std::str::from_utf8(&bytes[index..index + width]).ok()?);
        index += width;
    }
    None
}

pub(super) fn quoted_inner(bytes: &[u8], start: usize, end: usize) -> Option<(usize, usize)> {
    if end < start + 2 {
        return None;
    }
    let quote = bytes[start];
    let triple = end >= start + 6
        && bytes.get(start + 1) == Some(&quote)
        && bytes.get(start + 2) == Some(&quote);
    if triple {
        Some((start + 3, end - 3))
    } else {
        Some((start + 1, end - 1))
    }
}

pub(super) fn skip_ascii_ws(bytes: &[u8], mut index: usize) -> usize {
    while index < bytes.len() && matches!(bytes[index], b' ' | b'\t') {
        index += 1;
    }
    index
}

pub(super) fn utf8_width(first: u8) -> usize {
    match first {
        0x00..=0x7F => 1,
        0xC0..=0xDF => 2,
        0xE0..=0xEF => 3,
        0xF0..=0xF7 => 4,
        _ => 1,
    }
}
