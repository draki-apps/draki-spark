use std::collections::HashMap;
use std::path::Path;

pub(super) fn read_info_plist(bundle: &Path) -> Option<String> {
    let plist_path = bundle.join("Contents").join("Info.plist");
    let bytes = std::fs::read(&plist_path).ok()?;
    if bytes.starts_with(b"bplist") {
        return convert_binary_plist(&plist_path);
    }
    String::from_utf8(bytes).ok()
}

fn convert_binary_plist(path: &Path) -> Option<String> {
    let output = std::process::Command::new("plutil")
        .args(["-convert", "xml1", "-o", "-"])
        .arg(path)
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    String::from_utf8(output.stdout).ok()
}

pub(super) fn plist_value(xml: Option<&str>, key: &str) -> Option<String> {
    let xml = xml?;
    let needle = format!("<key>{key}</key>");
    let start = xml.find(&needle)?;
    let after = &xml[start + needle.len()..];
    let next_key = after.find("<key>").unwrap_or(after.len());
    let window = &after[..next_key];
    let open = window.find("<string>")?;
    let rest = &window[open + "<string>".len()..];
    let end = rest.find("</string>")?;
    let value = unescape_xml(rest[..end].trim());
    if value.is_empty() { None } else { Some(value) }
}

fn unescape_xml(value: &str) -> String {
    value
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

const ZH_LOCALES: &[&str] = &[
    "zh_CN", "zh-Hans", "zh_Hans", "zh-CN", "zh", "zh_TW", "zh_HK", "zh-Hant",
];

const ZH_LPROJ: &[&str] = &[
    "zh_CN.lproj",
    "zh-Hans.lproj",
    "zh_Hans.lproj",
    "zh-CN.lproj",
    "zh.lproj",
    "zh_TW.lproj",
    "zh_HK.lproj",
    "zh-Hant.lproj",
];

const ZH_DESKTOP_KEYS: &[&str] = &[
    "Name[zh_CN]",
    "Name[zh-CN]",
    "Name[zh_Hans]",
    "Name[zh-Hans]",
    "Name[zh]",
    "Name[zh_TW]",
    "Name[zh_HK]",
    "GenericName[zh_CN]",
    "GenericName[zh-Hans]",
];

pub(super) fn localized_bundle_names(bundle: &Path) -> Vec<String> {
    let mut names = Vec::new();
    let resources = bundle.join("Contents").join("Resources");
    if let Some(text) = read_resource_text(&resources.join("InfoPlist.loctable")) {
        for locale in ZH_LOCALES {
            if let Some(dict) = plist_dict_after_key(&text, locale) {
                push_plist_names(&mut names, dict);
            }
        }
    }
    for locale in ZH_LPROJ {
        if let Some(text) = read_resource_text(&resources.join(locale).join("InfoPlist.strings")) {
            push_strings_names(&mut names, &text);
        }
    }
    names
}

pub(super) fn localized_desktop_names(fields: &HashMap<String, String>) -> Vec<String> {
    let mut names = Vec::new();
    for key in ZH_DESKTOP_KEYS {
        if let Some(value) = fields.get(*key) {
            push_name(&mut names, value.clone());
        }
    }
    names
}

pub(super) fn extend_keywords(
    keywords: &mut Vec<String>,
    primary: &str,
    aliases: impl IntoIterator<Item = String>,
) {
    for alias in aliases {
        let alias = alias.trim();
        if alias.is_empty() || alias.eq_ignore_ascii_case(primary) {
            continue;
        }
        if keywords
            .iter()
            .any(|existing| existing.eq_ignore_ascii_case(alias))
        {
            continue;
        }
        keywords.push(alias.to_string());
    }
}

fn push_name(names: &mut Vec<String>, value: String) {
    let value = value.trim();
    if value.is_empty() {
        return;
    }
    if names
        .iter()
        .any(|existing| existing.eq_ignore_ascii_case(value))
    {
        return;
    }
    names.push(value.to_string());
}

fn push_plist_names(names: &mut Vec<String>, xml: &str) {
    for key in ["CFBundleDisplayName", "CFBundleName"] {
        if let Some(value) = plist_value(Some(xml), key) {
            push_name(names, value);
        }
    }
}

fn push_strings_names(names: &mut Vec<String>, text: &str) {
    if text.contains("<key>") {
        push_plist_names(names, text);
        return;
    }
    let cleaned = strip_strings_comments(text);
    for key in ["CFBundleDisplayName", "CFBundleName"] {
        if let Some(value) = strings_assignment(&cleaned, key) {
            push_name(names, value);
        }
    }
}

fn plist_dict_after_key<'a>(xml: &'a str, key: &str) -> Option<&'a str> {
    let needle = format!("<key>{key}</key>");
    let mut rest = xml;
    while let Some(pos) = rest.find(&needle) {
        let after = &rest[pos + needle.len()..];
        let trimmed = after.trim_start();
        if let Some(body) = trimmed.strip_prefix("<dict>") {
            return matching_dict_body(body);
        }
        rest = &rest[pos + needle.len()..];
    }
    None
}

fn matching_dict_body(body: &str) -> Option<&str> {
    let bytes = body.as_bytes();
    let mut depth = 1;
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index..].starts_with(b"<dict>") {
            depth += 1;
            index += "<dict>".len();
            continue;
        }
        if bytes[index..].starts_with(b"</dict>") {
            depth -= 1;
            if depth == 0 {
                return Some(&body[..index]);
            }
            index += "</dict>".len();
            continue;
        }
        index += 1;
    }
    None
}

fn strip_strings_comments(text: &str) -> String {
    let mut out = String::new();
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '/' && chars.peek() == Some(&'/') {
            chars.next();
            for next in chars.by_ref() {
                if next == '\n' {
                    out.push('\n');
                    break;
                }
            }
            continue;
        }
        if ch == '/' && chars.peek() == Some(&'*') {
            chars.next();
            while let Some(next) = chars.next() {
                if next == '*' && chars.peek() == Some(&'/') {
                    chars.next();
                    break;
                }
            }
            continue;
        }
        out.push(ch);
    }
    out
}

fn strings_assignment(text: &str, key: &str) -> Option<String> {
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        let Some((lhs, rhs)) = line.split_once('=') else {
            continue;
        };
        if unquote_strings(lhs.trim()) != key {
            continue;
        }
        let value = unquote_strings(rhs.trim().trim_end_matches(';').trim());
        if value.is_empty() {
            return None;
        }
        return Some(value);
    }
    None
}

fn unquote_strings(value: &str) -> String {
    let value = value.trim();
    let quoted = value
        .strip_prefix('"')
        .and_then(|rest| rest.strip_suffix('"'));
    let Some(inner) = quoted else {
        return value.trim_matches('\'').to_string();
    };
    let mut out = String::new();
    let mut chars = inner.chars();
    while let Some(ch) = chars.next() {
        if ch != '\\' {
            out.push(ch);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('r') => out.push('\r'),
            Some(other) => out.push(other),
            None => out.push('\\'),
        }
    }
    out
}

fn read_resource_text(path: &Path) -> Option<String> {
    let bytes = std::fs::read(path).ok()?;
    if bytes.starts_with(b"bplist") {
        return convert_binary_plist(path);
    }
    decode_resource_bytes(&bytes)
}

fn decode_resource_bytes(bytes: &[u8]) -> Option<String> {
    if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        return String::from_utf8(bytes[3..].to_vec()).ok();
    }
    if bytes.starts_with(&[0xFF, 0xFE]) {
        return decode_utf16(&bytes[2..], true);
    }
    if bytes.starts_with(&[0xFE, 0xFF]) {
        return decode_utf16(&bytes[2..], false);
    }
    if let Ok(text) = String::from_utf8(bytes.to_vec()) {
        return Some(text);
    }
    if bytes.len().is_multiple_of(2) {
        if let Some(text) = decode_utf16(bytes, true) {
            return Some(text);
        }
        if let Some(text) = decode_utf16(bytes, false) {
            return Some(text);
        }
    }
    None
}

fn decode_utf16(bytes: &[u8], little_endian: bool) -> Option<String> {
    if !bytes.len().is_multiple_of(2) {
        return None;
    }
    let units: Vec<u16> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|chunk| {
            if little_endian {
                u16::from_le_bytes(*chunk)
            } else {
                u16::from_be_bytes(*chunk)
            }
        })
        .collect();
    String::from_utf16(&units).ok()
}
