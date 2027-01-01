//! VS Code / Neovim JSONC snippet maps.

use std::collections::HashSet;

use anyhow::Context;

use super::snippets::{SnippetEntry, normalize_keywords};

pub(super) const MAX_SLUG_CHARS: usize = 60;

pub(super) fn parse_vscode_snippets_detailed(
    text: &str,
    file_stem: &str,
) -> anyhow::Result<(Vec<SnippetEntry>, usize)> {
    let cleaned = strip_jsonc(text);
    let value: serde_json::Value =
        serde_json::from_str(&cleaned).context("snippet JSON is invalid")?;
    let Some(map) = value.as_object() else {
        anyhow::bail!("snippet JSON is not an object");
    };
    let stem = import_stem(file_stem);
    let keyword = stem_keyword(file_stem);
    let mut keys: Vec<&str> = map.keys().map(String::as_str).collect();
    keys.sort_unstable();
    let mut snippets = Vec::new();
    let mut skipped = 0usize;
    let mut used_ids = HashSet::new();
    for key in keys {
        let Some(value) = map.get(key) else {
            continue;
        };
        if key.starts_with('$')
            && !value
                .as_object()
                .is_some_and(|object| object.contains_key("body"))
        {
            continue;
        }
        match snippet_from_vscode_value(key, value, &stem, keyword.as_deref(), &mut used_ids) {
            Some(entry) => snippets.push(entry),
            None => skipped += 1,
        }
    }
    Ok((snippets, skipped))
}

/// Parses a VS Code, Cursor, Windsurf, or Neovim JSONC snippet map.
pub fn parse_vscode_snippets_jsonc(
    text: &str,
    file_stem: &str,
) -> anyhow::Result<Vec<SnippetEntry>> {
    Ok(parse_vscode_snippets_detailed(text, file_stem)?.0)
}

fn snippet_from_vscode_value(
    key: &str,
    value: &serde_json::Value,
    stem: &str,
    stem_keyword: Option<&str>,
    used_ids: &mut HashSet<String>,
) -> Option<SnippetEntry> {
    let object = value.as_object()?;
    let body = join_snippet_body(string_list(object.get("body")?)?)?;
    let mut keywords = Vec::new();
    if let Some(prefix) = object.get("prefix") {
        keywords.extend(string_list(prefix)?);
    }
    if let Some(scope) = object.get("scope")
        && let Some(parts) = string_list(scope)
    {
        for part in parts {
            keywords.extend(scope_keywords(&part));
        }
    }
    if let Some(stem_keyword) = stem_keyword {
        keywords.push(stem_keyword.to_owned());
    }
    let description = object
        .get("description")
        .and_then(string_list)
        .map(|parts| parts.join("\n"))
        .unwrap_or_default();
    Some(SnippetEntry {
        id: allocate_import_id(stem, key, used_ids),
        name: vscode_snippet_name(key, &description),
        keywords: normalize_keywords(keywords),
        body,
    })
}

fn join_snippet_body(parts: Vec<String>) -> Option<String> {
    let body = parts.join("\n");
    if body.trim().is_empty() {
        None
    } else {
        Some(body)
    }
}

fn string_list(value: &serde_json::Value) -> Option<Vec<String>> {
    match value {
        serde_json::Value::String(text) => Some(vec![text.clone()]),
        serde_json::Value::Array(items) => {
            let mut texts = Vec::with_capacity(items.len());
            for item in items {
                let serde_json::Value::String(text) = item else {
                    return None;
                };
                texts.push(text.clone());
            }
            Some(texts)
        }
        _ => None,
    }
}

fn scope_keywords(scope: &str) -> Vec<String> {
    scope
        .split(',')
        .map(str::trim)
        .filter(|token| !token.is_empty())
        .map(str::to_owned)
        .collect()
}

fn vscode_snippet_name(key: &str, description: &str) -> String {
    let key = key.trim();
    if !key.is_empty() {
        return key.to_owned();
    }
    for line in description.lines() {
        let line = line.trim();
        if !line.is_empty() {
            return line.to_owned();
        }
    }
    "Snippet".to_owned()
}

fn allocate_import_id(stem: &str, key: &str, used: &mut HashSet<String>) -> String {
    let key_slug = import_slug(key);
    let mut candidate = format!("vscode:{stem}:{key_slug}");
    if used.insert(candidate.clone()) {
        return candidate;
    }
    for suffix in 2..10_000 {
        candidate = format!("vscode:{stem}:{key_slug}-{suffix}");
        if used.insert(candidate.clone()) {
            return candidate;
        }
    }
    candidate = format!("vscode:{stem}:{key_slug}-{}", used.len());
    let _ = used.insert(candidate.clone());
    candidate
}

fn import_stem(file_stem: &str) -> String {
    let slug = slugify_token(file_stem);
    if slug.is_empty() {
        "snippets".to_owned()
    } else {
        slug
    }
}

fn import_slug(value: &str) -> String {
    let slug = slugify_token(value);
    if slug.is_empty() {
        "snippet".to_owned()
    } else {
        slug
    }
}

fn stem_keyword(file_stem: &str) -> Option<String> {
    let slug = slugify_token(file_stem);
    if slug.is_empty() || slug.eq_ignore_ascii_case("global") {
        None
    } else {
        Some(slug)
    }
}

pub(super) fn slugify_token(value: &str) -> String {
    let mut slug = String::new();
    let mut pending_dash = false;
    for ch in value.chars() {
        if ch.is_alphanumeric() {
            if pending_dash && !slug.is_empty() {
                slug.push('-');
            }
            pending_dash = false;
            slug.push(if ch.is_ascii() {
                ch.to_ascii_lowercase()
            } else {
                ch
            });
        } else {
            pending_dash = true;
        }
    }
    let mut truncated = String::new();
    for (index, ch) in slug.chars().enumerate() {
        if index >= MAX_SLUG_CHARS {
            break;
        }
        truncated.push(ch);
    }
    while truncated.ends_with('-') {
        truncated.pop();
    }
    truncated
}

/// Removes JSONC comments and trailing commas without touching string contents.
fn strip_jsonc(input: &str) -> String {
    let input = input.strip_prefix('\u{feff}').unwrap_or(input);
    let chars: Vec<char> = input.chars().collect();
    let mut stripped = String::with_capacity(input.len());
    let mut index = 0;
    let mut in_string = false;
    while index < chars.len() {
        let ch = chars[index];
        if in_string {
            stripped.push(ch);
            if ch == '\\' && index + 1 < chars.len() {
                stripped.push(chars[index + 1]);
                index += 2;
                continue;
            }
            if ch == '"' {
                in_string = false;
            }
            index += 1;
            continue;
        }
        if ch == '"' {
            in_string = true;
            stripped.push(ch);
            index += 1;
            continue;
        }
        if ch == '/' && index + 1 < chars.len() && chars[index + 1] == '/' {
            index += 2;
            while index < chars.len() && chars[index] != '\n' {
                index += 1;
            }
            continue;
        }
        if ch == '/' && index + 1 < chars.len() && chars[index + 1] == '*' {
            index += 2;
            while index + 1 < chars.len() && !(chars[index] == '*' && chars[index + 1] == '/') {
                index += 1;
            }
            index = if index + 1 < chars.len() {
                index + 2
            } else {
                chars.len()
            };
            continue;
        }
        stripped.push(ch);
        index += 1;
    }
    strip_trailing_commas(&stripped)
}

fn strip_trailing_commas(input: &str) -> String {
    let chars: Vec<char> = input.chars().collect();
    let mut out = String::with_capacity(input.len());
    let mut index = 0;
    let mut in_string = false;
    while index < chars.len() {
        let ch = chars[index];
        if in_string {
            out.push(ch);
            if ch == '\\' && index + 1 < chars.len() {
                out.push(chars[index + 1]);
                index += 2;
                continue;
            }
            if ch == '"' {
                in_string = false;
            }
            index += 1;
            continue;
        }
        if ch == '"' {
            in_string = true;
            out.push(ch);
            index += 1;
            continue;
        }
        if ch == ','
            && next_non_whitespace(&chars, index + 1).is_some_and(|next| next == '}' || next == ']')
        {
            index += 1;
            continue;
        }
        out.push(ch);
        index += 1;
    }
    out
}

fn next_non_whitespace(chars: &[char], mut index: usize) -> Option<char> {
    while index < chars.len() && chars[index].is_whitespace() {
        index += 1;
    }
    chars.get(index).copied()
}
