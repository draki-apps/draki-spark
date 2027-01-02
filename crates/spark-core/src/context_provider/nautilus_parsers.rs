use std::path::PathBuf;

use super::super::paths::{normalize_path, path_has_control_chars, str_has_control_chars};

pub(in crate::context_provider) fn parse_gdbus_open_locations(stdout: &str) -> Vec<String> {
    let mut uris = Vec::new();
    let mut chars = stdout.chars();
    while let Some(ch) = chars.next() {
        if ch != '\'' && ch != '"' {
            continue;
        }
        let quote = ch;
        let mut unescaped = String::new();
        let mut closed = false;
        while let Some(inner) = chars.next() {
            if inner == '\\' {
                if let Some(escaped) = chars.next() {
                    unescaped.push(escaped);
                }
                continue;
            }
            if inner == quote {
                closed = true;
                break;
            }
            unescaped.push(inner);
        }
        if !closed {
            break;
        }
        let token = unescaped.trim();
        if token.contains("://")
            && !str_has_control_chars(token)
            && !uris.iter().any(|existing| existing == token)
        {
            uris.push(token.to_owned());
        }
    }
    uris
}

pub(in crate::context_provider) fn unquote_gvariant_scalar(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    let quote = trimmed
        .chars()
        .next()
        .filter(|ch| matches!(ch, '\'' | '"'))?;
    let inner = trimmed.strip_prefix(quote)?.strip_suffix(quote)?;
    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            if let Some(escaped) = chars.next() {
                out.push(escaped);
            }
        } else {
            out.push(ch);
        }
    }
    let cleaned = out.trim();
    (!cleaned.is_empty() && !str_has_control_chars(cleaned)).then(|| cleaned.to_owned())
}

pub(in crate::context_provider) fn gio_info_argv(uri: &str) -> [&str; 4] {
    [
        "info",
        "--attributes=standard::display-name,standard::type",
        "--",
        uri,
    ]
}

pub(in crate::context_provider) fn parse_gio_info_local_path(stdout: &str) -> Option<PathBuf> {
    stdout.lines().find_map(|line| {
        let path = line.trim().strip_prefix("local path:")?.trim();
        (path.starts_with('/') && !str_has_control_chars(path))
            .then(|| normalize_path(PathBuf::from(path)))
    })
}

pub(in crate::context_provider) fn is_valid_x11_hex_id(token: &str) -> bool {
    let Some(hex) = token
        .strip_prefix("0x")
        .or_else(|| token.strip_prefix("0X"))
    else {
        return false;
    };
    !hex.is_empty()
        && hex.len() <= 16
        && hex.bytes().all(|b| b.is_ascii_hexdigit())
        && u64::from_str_radix(hex, 16).is_ok_and(|id| id != 0)
}

pub(in crate::context_provider) fn extract_xprop_title(props: &str) -> Option<String> {
    let mut fallback = None;
    for line in props.lines() {
        let trimmed = line.trim();
        let is_net_wm = trimmed.starts_with("_NET_WM_NAME");
        if !is_net_wm && !trimmed.starts_with("WM_NAME") {
            continue;
        }
        let Some((_, rhs)) = trimmed.split_once('=') else {
            continue;
        };
        let Some(title) = unquote_xprop_string(rhs) else {
            continue;
        };
        if is_net_wm {
            return Some(title);
        }
        if fallback.is_none() {
            fallback = Some(title);
        }
    }
    fallback
}

fn unquote_xprop_string(rhs: &str) -> Option<String> {
    let trimmed = rhs.trim();
    let mut chars = trimmed.chars();
    let first = chars.find(|&ch| ch == '"');
    let raw = if first.is_some() {
        let mut buf = String::with_capacity(trimmed.len());
        while let Some(ch) = chars.next() {
            if ch == '\\' {
                if let Some(escaped) = chars.next() {
                    buf.push(escaped);
                }
            } else if ch == '"' {
                break;
            } else {
                buf.push(ch);
            }
        }
        buf
    } else {
        trimmed.to_owned()
    };
    let clean = raw.trim();
    (!clean.is_empty() && !str_has_control_chars(clean)).then(|| clean.to_owned())
}

#[cfg_attr(not(any(target_os = "linux", all(test, unix))), allow(dead_code))]
pub(in crate::context_provider) fn parse_selection_lines(text: &str) -> Vec<PathBuf> {
    text.lines()
        .filter_map(|line| {
            let t = line.trim();
            if t.is_empty() || t.starts_with('#') || str_has_control_chars(t) {
                return None;
            }
            if let Ok(url) = url::Url::parse(t) {
                (url.scheme() == "file")
                    .then(|| url.to_file_path().ok())
                    .flatten()
                    .map(normalize_path)
                    .filter(|p| !path_has_control_chars(p))
            } else {
                t.starts_with('/').then(|| normalize_path(PathBuf::from(t)))
            }
        })
        .collect()
}
