use super::text::truncate_utf8_cluster_safe;

pub(crate) const MAX_XML_NESTING_DEPTH: i32 = 64;
pub(crate) const MAX_OFFICE_ELEMENTS: usize = 512;

enum CloseScan {
    Closed(usize),
    UnclosedToEof,
    DepthExceeded,
}

pub(super) fn element_inners<'a>(xml: &'a str, locals: &[&str]) -> Vec<(&'a str, &'a str)> {
    let bytes = xml.as_bytes();
    let mut found = Vec::new();
    let mut unclosed_locals: Vec<&str> = Vec::new();
    let mut index = 0usize;
    while index < bytes.len() && found.len() < MAX_OFFICE_ELEMENTS {
        if bytes[index] == b'<'
            && let Some((local, _)) = tag_local_name(xml, index)
            && locals.contains(&local)
            && !unclosed_locals.contains(&local)
            && let Some(relative) = xml[index..].find('>')
        {
            let tag_end = index + relative;
            let self_closing = tag_end > index && bytes[tag_end - 1] == b'/';
            if self_closing {
                found.push((local, ""));
                index = tag_end + 1;
                continue;
            }
            match find_matching_close(xml, tag_end + 1, local) {
                CloseScan::Closed(close_at) => {
                    found.push((local, &xml[tag_end + 1..close_at]));
                    index = skip_close_tag(xml, close_at);
                    continue;
                }
                CloseScan::UnclosedToEof => {
                    // No matching closing tag exists anywhere in the remaining suffix;
                    // memoize so malformed `<p><p><p>...` inputs stay strictly O(N).
                    unclosed_locals.push(local);
                    index = tag_end + 1;
                    continue;
                }
                CloseScan::DepthExceeded => {
                    break;
                }
            }
        }
        index += 1;
    }
    found
}

pub(super) fn tag_local_name(xml: &str, index: usize) -> Option<(&str, usize)> {
    let bytes = xml.as_bytes();
    if bytes.get(index) != Some(&b'<') {
        return None;
    }
    let mut cursor = index + 1;
    if matches!(bytes.get(cursor), Some(b'/' | b'!' | b'?')) {
        return None;
    }
    let start = cursor;
    while cursor < bytes.len() {
        let byte = bytes[cursor];
        if byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b':' | b'-' | b'.') {
            cursor += 1;
            continue;
        }
        break;
    }
    if cursor == start {
        return None;
    }
    let name = &xml[start..cursor];
    let local = name.rsplit(':').next().unwrap_or(name);
    let next = bytes.get(cursor).copied().unwrap_or(b'>');
    if !(next.is_ascii_whitespace() || next == b'>' || next == b'/') {
        return None;
    }
    Some((local, cursor))
}

pub(super) fn is_close_tag(xml: &str, index: usize, local: &str) -> bool {
    let bytes = xml.as_bytes();
    if bytes.get(index) != Some(&b'<') || bytes.get(index + 1) != Some(&b'/') {
        return false;
    }
    let start = index + 2;
    let mut cursor = start;
    while cursor < bytes.len() {
        let byte = bytes[cursor];
        if byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b':' | b'-' | b'.') {
            cursor += 1;
            continue;
        }
        break;
    }
    let name = &xml[start..cursor];
    let got = name.rsplit(':').next().unwrap_or(name);
    got == local && matches!(bytes.get(cursor), Some(b'>' | b' ' | b'\t' | b'\n' | b'\r'))
}

fn find_matching_close(xml: &str, from: usize, local: &str) -> CloseScan {
    let bytes = xml.as_bytes();
    let mut depth = 1i32;
    let mut index = from;
    while index < bytes.len() {
        if bytes[index] == b'<' {
            if let Some((name, _)) = tag_local_name(xml, index) {
                if name == local
                    && let Some(relative) = xml[index..].find('>')
                {
                    let tag_end = index + relative;
                    let self_closing = tag_end > index && bytes[tag_end - 1] == b'/';
                    if !self_closing {
                        depth += 1;
                        if depth > MAX_XML_NESTING_DEPTH {
                            return CloseScan::DepthExceeded;
                        }
                    }
                    index = tag_end + 1;
                    continue;
                }
            } else if is_close_tag(xml, index, local) {
                depth -= 1;
                if depth == 0 {
                    return CloseScan::Closed(index);
                }
            }
        }
        index += 1;
    }
    CloseScan::UnclosedToEof
}

pub(super) fn skip_close_tag(xml: &str, index: usize) -> usize {
    xml[index..]
        .find('>')
        .map(|relative| index + relative + 1)
        .unwrap_or(xml.len())
}

pub(super) fn element_text(inner: &str) -> String {
    let mut raw = String::new();
    let bytes = inner.as_bytes();
    let mut index = 0usize;
    while index < bytes.len() {
        if bytes[index] == b'<' {
            if inner[index..].starts_with("<!--") {
                index = inner[index..]
                    .find("-->")
                    .map(|relative| index + relative + 3)
                    .unwrap_or(inner.len());
                continue;
            }
            if inner[index..].starts_with("<![CDATA[") {
                let start = index + "<![CDATA[".len();
                if let Some(relative) = inner[start..].find("]]>") {
                    raw.push_str(&inner[start..start + relative]);
                    index = start + relative + 3;
                } else {
                    break;
                }
                continue;
            }
            index = inner[index..]
                .find('>')
                .map(|relative| index + relative + 1)
                .unwrap_or(inner.len());
            continue;
        }
        let next = inner[index..]
            .find('<')
            .map(|relative| index + relative)
            .unwrap_or(inner.len());
        raw.push_str(&inner[index..next]);
        index = next;
    }
    decode_xml_entities(&raw)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .trim()
        .to_string()
}

pub(super) fn decode_xml_entities(text: &str) -> String {
    if !text.contains('&') {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find('&') {
        out.push_str(&rest[..start]);
        rest = &rest[start + 1..];
        let Some(end) = rest.find(';') else {
            out.push('&');
            break;
        };
        if end > 16 {
            out.push('&');
            continue;
        }
        let entity = &rest[..end];
        rest = &rest[end + 1..];
        match entity {
            "amp" => out.push('&'),
            "lt" => out.push('<'),
            "gt" => out.push('>'),
            "quot" => out.push('"'),
            "apos" => out.push('\''),
            _ => {
                let code = entity.strip_prefix('#').and_then(|body| {
                    if let Some(hex) = body.strip_prefix(['x', 'X']) {
                        u32::from_str_radix(hex, 16).ok()
                    } else {
                        body.parse().ok()
                    }
                });
                if let Some(ch) = code.and_then(char::from_u32) {
                    out.push(ch);
                } else {
                    out.push('&');
                    out.push_str(entity);
                    out.push(';');
                }
            }
        }
    }
    out.push_str(rest);
    out
}

pub(super) fn collapse_whitespace(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub(super) fn bound_text(text: &str, max: usize) -> (String, bool) {
    let (sliced, truncated) = truncate_utf8_cluster_safe(text, max);
    (sliced.to_string(), truncated)
}
