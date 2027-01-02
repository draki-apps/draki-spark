//! Content-style heuristics and text stats for non-file rich split previews.

use crate::runtime_bridge::PreviewDirEntrySnapshot;

pub(crate) fn compute_text_stats(text: &str) -> (usize, usize, usize) {
    if text.is_empty() {
        return (0, 0, 0);
    }
    (
        text.lines().count().max(1),
        text.split_whitespace().count(),
        text.chars().count(),
    )
}

pub(super) fn build_stats_entries(body: &str) -> Vec<PreviewDirEntrySnapshot> {
    let (lines, words, chars) = compute_text_stats(body);
    vec![
        stat_entry("stat:lines", if lines == 1 { "line" } else { "lines" }, lines),
        stat_entry("stat:words", if words == 1 { "word" } else { "words" }, words),
        stat_entry("stat:chars", if chars == 1 { "char" } else { "chars" }, chars),
    ]
}

fn stat_entry(key: &str, label: &str, value: usize) -> PreviewDirEntrySnapshot {
    PreviewDirEntrySnapshot {
        name: label.to_string(),
        path: key.to_string(),
        is_dir: true,
        meta: value.to_string(),
    }
}

pub(super) fn push_meta(out: &mut Vec<PreviewDirEntrySnapshot>, label: &str, value: &str) {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return;
    }
    out.push(PreviewDirEntrySnapshot {
        name: label.to_string(),
        path: format!("meta:{}:{}", out.len(), label.to_ascii_lowercase()),
        is_dir: false,
        meta: trimmed.to_string(),
    });
}

pub(crate) fn classify_body_style(text: &str, default_lang: &str) -> (&'static str, String) {
    let trimmed = text.trim();
    let looks_json = (trimmed.starts_with('{') && trimmed.ends_with('}'))
        || (trimmed.starts_with('[') && trimmed.ends_with(']'));
    if looks_json && serde_json::from_str::<serde_json::Value>(trimmed).is_ok() {
        return ("detail-code", "json".to_string());
    }
    if trimmed.contains("-----BEGIN ") {
        return ("detail-code", "pem".to_string());
    }
    if is_shell_script(trimmed) {
        return ("detail-code", "shell".to_string());
    }
    if trimmed.contains("pub fn ")
        || trimmed.starts_with("fn ")
        || (trimmed.contains("fn ") && (trimmed.contains("->") || trimmed.contains("println!(")))
        || trimmed.contains("use std::")
        || trimmed.contains("#[derive(")
    {
        return ("detail-code", "rust".to_string());
    }
    if trimmed.contains("export function ")
        || trimmed.contains("export const ")
        || (trimmed.contains("interface ") && trimmed.contains('{'))
        || trimmed.contains("=> {")
    {
        return ("detail-code", "typescript".to_string());
    }
    let upper = trimmed.to_ascii_uppercase();
    if (upper.starts_with("SELECT ") && upper.contains(" FROM "))
        || upper.starts_with("INSERT INTO ")
        || upper.starts_with("CREATE TABLE ")
    {
        return ("detail-code", "sql".to_string());
    }
    if trimmed.starts_with("<!DOCTYPE")
        || trimmed.starts_with("<html")
        || trimmed.starts_with("<svg")
    {
        return ("detail-code", "html".to_string());
    }
    if trimmed.contains("://") && !trimmed.contains(' ') && trimmed.lines().count() == 1 {
        return ("detail-code", "url".to_string());
    }
    ("detail-text", default_lang.to_string())
}

fn is_shell_script(trimmed: &str) -> bool {
    const PREFIXES: &[&str] = &[
        "$ ", "cargo ", "pnpm ", "npm ", "docker ", "kubectl ", "curl ", "export ",
    ];
    trimmed.starts_with("#!")
        || trimmed.lines().any(|line| {
            let start = line.trim_start();
            PREFIXES.iter().any(|p| start.starts_with(p))
        })
}

pub(super) fn parse_browser_profile(id: &str, prefix: &str, badge: &str) -> (String, String) {
    if let Some(rest) = id.strip_prefix(prefix) {
        let mut parts = rest.splitn(3, ':');
        let browser = parts.next().unwrap_or("").trim();
        let profile = parts.next().unwrap_or("").trim();
        let chosen = if browser.is_empty() {
            badge.trim()
        } else {
            browser
        };
        return (chosen.to_string(), profile.to_string());
    }
    (badge.trim().to_string(), String::new())
}

pub(super) fn split_folder_and_url(subtitle: &str, preview_text: &str) -> (String, String) {
    if !preview_text.trim().is_empty() {
        return (String::new(), preview_text.trim().to_string());
    }
    if let Some((folder, url)) = subtitle.rsplit_once(" · ")
        && url.contains("://")
    {
        return (folder.trim().to_string(), url.trim().to_string());
    }
    (String::new(), subtitle.trim().to_string())
}

pub(super) fn extract_url_host(raw: &str) -> Option<String> {
    url::Url::parse(raw.trim())
        .ok()
        .and_then(|parsed| parsed.host_str().map(str::to_string))
        .filter(|host| !host.is_empty())
}
