//! Rich split-pane text and detail previews for non-file launcher rows
//! (`clipboard`, `snippets`, `bookmarks`, `browser-history`, `devtools`, `jwt-cert`, `ai`).

#[path = "preview_rich_style.rs"]
mod style;

#[cfg(test)]
pub(crate) use style::compute_text_stats;
use style::{
    build_stats_entries, classify_body_style, extract_url_host, parse_browser_profile, push_meta,
    split_folder_and_url,
};

use super::super::super::DisplayItem;
use super::super::triggers::clipboard_image_on_disk;
use crate::runtime_bridge::{PreviewDirEntrySnapshot, PreviewSnapshot};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RichItemCategory {
    Clipboard,
    Snippets,
    Bookmarks,
    BrowserHistory,
    Devtools,
    JwtCert,
    Ai,
}

pub(crate) fn classify_rich_item(item: &DisplayItem) -> Option<RichItemCategory> {
    if item.primary_action == "complete_query" && item.preview_text.trim().is_empty() {
        return None;
    }
    if !item.path.trim().is_empty()
        || clipboard_image_on_disk(&item.kind, &item.path)
        || item.icon_key == "qrcode"
    {
        return None;
    }
    if item.preview_text.trim().is_empty() && item.subtitle.trim().is_empty() {
        return None;
    }
    let id = item.id.as_str();
    if item.kind == "clipboard" || id.starts_with("clipboard:") {
        return Some(RichItemCategory::Clipboard);
    }
    if id.starts_with("snippets:")
        || item.icon_key == "snippet"
        || item.badge.eq_ignore_ascii_case("snippet")
        || item.badge == "Fill…"
    {
        return Some(RichItemCategory::Snippets);
    }
    if id.starts_with("bookmarks:") {
        return Some(RichItemCategory::Bookmarks);
    }
    if id.starts_with("browser-history:") {
        return Some(RichItemCategory::BrowserHistory);
    }
    if id.starts_with("dev-") || id.starts_with("devtools:") {
        return Some(RichItemCategory::Devtools);
    }
    if id.starts_with("jwt-cert:") {
        if id.ends_with(":hint") && item.preview_text.trim().is_empty() {
            return None;
        }
        return Some(RichItemCategory::JwtCert);
    }
    if id.starts_with("ai:") {
        return Some(RichItemCategory::Ai);
    }
    None
}

pub(crate) fn can_rich_preview_item(item: &DisplayItem) -> bool {
    classify_rich_item(item).is_some()
}

pub(crate) fn should_auto_open_rich_preview(_trigger_kind: &str, item: &DisplayItem) -> bool {
    matches!(classify_rich_item(item), Some(RichItemCategory::JwtCert))
}

pub(crate) fn build_rich_item_preview(item: &DisplayItem) -> Option<PreviewSnapshot> {
    let spec = match classify_rich_item(item)? {
        RichItemCategory::Clipboard => build_clipboard_spec(item),
        RichItemCategory::Snippets => build_snippet_spec(item),
        RichItemCategory::Bookmarks => build_bookmark_spec(item),
        RichItemCategory::BrowserHistory => build_history_spec(item),
        RichItemCategory::Devtools => build_devtools_spec(item),
        RichItemCategory::JwtCert => build_jwt_cert_spec(item),
        RichItemCategory::Ai => build_ai_spec(item),
    };
    let mut entries = build_stats_entries(&spec.body);
    entries.extend(spec.meta);
    Some(PreviewSnapshot {
        stale: false,
        path: String::new(),
        name: spec.name,
        kind: spec.kind.to_string(),
        language: spec.language,
        summary: spec.summary,
        markdown: spec.body,
        entries,
        grep_lines: Vec::new(),
        truncated: false,
        image_path: String::new(),
        width: 0,
        height: 0,
        page: 0,
        page_count: 0,
        duration_ms: 0,
    })
}

struct RichSpec {
    name: String,
    summary: String,
    kind: &'static str,
    language: String,
    body: String,
    meta: Vec<PreviewDirEntrySnapshot>,
}

fn non_empty_or(primary: &str, fallback: &str) -> String {
    if primary.is_empty() {
        fallback.to_string()
    } else {
        primary.to_string()
    }
}

fn build_clipboard_spec(item: &DisplayItem) -> RichSpec {
    let body = non_empty_or(&item.preview_text, &item.title);
    let (kind, language) = classify_body_style(&body, "text");
    let mut meta = Vec::new();
    push_meta(&mut meta, "Source", &item.subtitle);
    push_meta(&mut meta, "Status", &item.badge);
    RichSpec {
        name: "Clipboard".to_string(),
        summary: non_empty_or(&item.subtitle, "Clipboard entry"),
        kind,
        language,
        body,
        meta,
    }
}

fn build_snippet_spec(item: &DisplayItem) -> RichSpec {
    let (body, keywords) = resolve_full_snippet_body(item);
    let has_vars = body.contains("${") || body.contains("{date}") || body.contains("{datetime}");
    let (mut kind, language) =
        classify_body_style(&body, if has_vars { "template" } else { "snippet" });
    if has_vars && kind == "detail-text" {
        kind = "detail-code";
    }
    let mut meta = Vec::new();
    if !keywords.is_empty() {
        push_meta(&mut meta, "Keywords", &keywords.join(", "));
    }
    push_meta(&mut meta, "Mode", &item.badge);
    RichSpec {
        name: non_empty_or(&item.title, "Snippet"),
        summary: "Snippet expansion".to_string(),
        kind,
        language,
        body,
        meta,
    }
}

fn resolve_full_snippet_body(item: &DisplayItem) -> (String, Vec<String>) {
    if let Some(snip_id) = item.id.strip_prefix("snippets:")
        && item.preview_text.chars().count() >= 240
        && let Some(card) = crate::runtime_bridge::list_snippets()
            .into_iter()
            .find(|card| card.id == snip_id)
    {
        let chosen = if card.body.chars().count() > item.preview_text.chars().count() {
            card.body
        } else {
            item.preview_text.clone()
        };
        return (chosen, card.keywords);
    }
    (non_empty_or(&item.preview_text, &item.subtitle), Vec::new())
}

fn build_bookmark_spec(item: &DisplayItem) -> RichSpec {
    let (browser, profile) = parse_browser_profile(&item.id, "bookmarks:", &item.badge);
    let (folder, url) = split_folder_and_url(&item.subtitle, &item.preview_text);
    let mut meta = Vec::new();
    push_meta(&mut meta, "Title", &item.title);
    push_meta(&mut meta, "Browser", &browser);
    push_meta(&mut meta, "Profile", &profile);
    push_meta(&mut meta, "Folder", &folder);
    if let Some(host) = extract_url_host(&url) {
        push_meta(&mut meta, "Host", &host);
    }
    let summary = if folder.is_empty() {
        browser
    } else {
        format!("{browser} · {folder}")
    };
    RichSpec {
        name: non_empty_or(&item.title, "Bookmark"),
        summary,
        kind: "detail-code",
        language: "url".to_string(),
        body: url,
        meta,
    }
}

fn build_history_spec(item: &DisplayItem) -> RichSpec {
    let (browser, profile) = parse_browser_profile(&item.id, "browser-history:", &item.badge);
    let url = if item.preview_text.trim().is_empty() {
        item.subtitle.clone()
    } else {
        item.preview_text.clone()
    };
    let mut meta = Vec::new();
    push_meta(&mut meta, "Title", &item.title);
    push_meta(&mut meta, "Browser", &browser);
    push_meta(&mut meta, "Profile", &profile);
    if let Some(host) = extract_url_host(&url) {
        push_meta(&mut meta, "Host", &host);
    }
    let summary = if browser.is_empty() {
        "Browser history".to_string()
    } else {
        format!("{browser} · History")
    };
    RichSpec {
        name: non_empty_or(&item.title, "History"),
        summary,
        kind: "detail-code",
        language: "url".to_string(),
        body: url,
        meta,
    }
}

fn build_devtools_spec(item: &DisplayItem) -> RichSpec {
    let body = non_empty_or(&item.preview_text, &item.title);
    let badge_lang = item.badge.trim().to_ascii_lowercase();
    let fallback = if badge_lang.is_empty() {
        "devtools"
    } else {
        badge_lang.as_str()
    };
    let (_, language) = classify_body_style(&body, fallback);
    let mut meta = Vec::new();
    push_meta(&mut meta, "Info", &item.subtitle);
    RichSpec {
        name: non_empty_or(&item.title, "Devtools"),
        summary: non_empty_or(&item.subtitle, "Developer utility"),
        kind: "detail-code",
        language,
        body,
        meta,
    }
}

fn build_jwt_cert_spec(item: &DisplayItem) -> RichSpec {
    let has_md = item.preview_text.starts_with("## JWT")
        || item.preview_text.starts_with("## X.509")
        || item.preview_text.contains("```");
    let body = non_empty_or(&item.preview_text, &item.title);
    let language = if item.preview_text.starts_with("## X.509") || item.id.ends_with(":cert") {
        "x509".to_string()
    } else {
        "jwt".to_string()
    };
    let mut meta = Vec::new();
    push_meta(&mut meta, "Status", &item.badge);
    push_meta(&mut meta, "Subject", &item.subtitle);
    RichSpec {
        name: non_empty_or(&item.title, "JWT & Certificate"),
        summary: item.subtitle.clone(),
        kind: if has_md {
            "detail-markdown"
        } else {
            "detail-code"
        },
        language,
        body,
        meta,
    }
}

fn build_ai_spec(item: &DisplayItem) -> RichSpec {
    let model_id = item.id.strip_prefix("ai:").unwrap_or("");
    let has_prompt = !item.preview_text.trim().is_empty();
    let body = if has_prompt {
        item.preview_text.clone()
    } else {
        format!("{}\n\n{}", item.title, item.subtitle)
    };
    let (kind, language) = classify_body_style(&body, if has_prompt { "prompt" } else { "ai" });
    let mut meta = Vec::new();
    push_meta(&mut meta, "Model", model_id);
    push_meta(&mut meta, "Target", &item.subtitle);
    RichSpec {
        name: non_empty_or(&item.title, "AI Chat"),
        summary: item.subtitle.clone(),
        kind,
        language,
        body,
        meta,
    }
}
