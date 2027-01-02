//! Keyword web-search providers and empty-result fallbacks.

mod url_template;

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::model::{ItemAction, ItemKind, NamedAction, SearchItem, TriggerBadge, TriggerKind};

use url_template::{
    MAX_WEB_SEARCH_CONFIG_BYTES, apply_template, normalize_http_scheme, read_bounded_text,
};
pub use url_template::{encode_query_rfc3986, is_allowed_search_url_template};

const MAX_CUSTOM_ENGINES: usize = 128;

/// One configurable search engine. `%s` in `url_template` is replaced with the encoded query.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebSearchEngine {
    pub id: String,
    pub name: String,
    pub keyword: String,
    pub url_template: String,
    pub icon_key: String,
    pub accent_hex: String,
    pub is_fallback: bool,
}

/// Ordered catalog of web search engines.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebSearchRegistry {
    engines: Vec<WebSearchEngine>,
}

impl WebSearchRegistry {
    /// Built-in Google, DuckDuckGo, GitHub, Wikipedia, and YouTube engines.
    pub fn with_defaults() -> Self {
        Self {
            engines: default_engines(),
        }
    }

    /// Loads a JSON array, `{ "engines": [...] }`, or TOML `[[engines]]` document.
    ///
    /// Missing, oversized, corrupt, or empty/disallowed engine lists fall back to
    /// [`Self::with_defaults`].
    pub fn load_or_default(path: &Path) -> Self {
        let Some(text) = read_bounded_text(path, MAX_WEB_SEARCH_CONFIG_BYTES) else {
            return Self::with_defaults();
        };
        match parse_engine_list(&text) {
            Some(engines) if !engines.is_empty() => Self { engines },
            _ => Self::with_defaults(),
        }
    }

    /// Engines in catalog order.
    pub fn engines(&self) -> &[WebSearchEngine] {
        &self.engines
    }

    /// Matches a bare keyword (`gg`) or `keyword query`, before Space is required.
    pub fn match_trigger(&self, raw: &str) -> Option<(TriggerBadge, SearchItem)> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return None;
        }
        let (keyword, query) = split_keyword(trimmed);
        let engine = self.engines.iter().find(|engine| {
            !engine.keyword.is_empty()
                && engine.keyword.eq_ignore_ascii_case(keyword)
                && is_allowed_search_url_template(&engine.url_template)
        })?;
        let url = apply_template(&engine.url_template, query);
        let item = web_item(engine, query, &url, 8_000);
        Some((badge_for(engine), item))
    }

    /// Fallback rows for engines marked `is_fallback`, encoding the whole trimmed query.
    pub fn fallback_items(&self, raw: &str) -> Vec<SearchItem> {
        let query = raw.trim();
        if query.is_empty() {
            return Vec::new();
        }
        self.engines
            .iter()
            .filter(|engine| {
                engine.is_fallback && is_allowed_search_url_template(&engine.url_template)
            })
            .enumerate()
            .map(|(index, engine)| {
                let url = apply_template(&engine.url_template, query);
                let score = 4_000 - i64::try_from(index).unwrap_or(0) * 10;
                web_item(engine, query, &url, score)
            })
            .collect()
    }
}

fn default_engines() -> Vec<WebSearchEngine> {
    vec![
        engine(
            "google",
            "Google",
            "gg",
            "https://www.google.com/search?q=%s",
            "google",
            "#4285F4",
            true,
        ),
        engine(
            "duckduckgo",
            "DuckDuckGo",
            "ddg",
            "https://duckduckgo.com/?q=%s",
            "duckduckgo",
            "#DE5833",
            true,
        ),
        engine(
            "github",
            "GitHub",
            "gh",
            "https://github.com/search?q=%s",
            "github",
            "#24292F",
            false,
        ),
        engine(
            "wikipedia",
            "Wikipedia",
            "wiki",
            "https://en.wikipedia.org/wiki/Special:Search?search=%s",
            "wiki",
            "#6366F1",
            true,
        ),
        engine(
            "youtube",
            "YouTube",
            "yt",
            "https://www.youtube.com/results?search_query=%s",
            "youtube",
            "#FF0000",
            false,
        ),
    ]
}

fn engine(
    id: &str,
    name: &str,
    keyword: &str,
    url_template: &str,
    icon_key: &str,
    accent_hex: &str,
    is_fallback: bool,
) -> WebSearchEngine {
    WebSearchEngine {
        id: id.to_string(),
        name: name.to_string(),
        keyword: keyword.to_string(),
        url_template: url_template.to_string(),
        icon_key: icon_key.to_string(),
        accent_hex: accent_hex.to_string(),
        is_fallback,
    }
}

#[derive(Deserialize)]
struct EngineDocument {
    engines: Vec<WebSearchEngine>,
}

fn parse_engine_list(text: &str) -> Option<Vec<WebSearchEngine>> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    let raw_engines = if let Ok(engines) = serde_json::from_str::<Vec<WebSearchEngine>>(text) {
        engines
    } else if let Ok(document) = serde_json::from_str::<EngineDocument>(text) {
        document.engines
    } else {
        toml::from_str::<EngineDocument>(text).ok()?.engines
    };
    let sanitized: Vec<WebSearchEngine> = raw_engines
        .into_iter()
        .filter_map(sanitize_engine)
        .take(MAX_CUSTOM_ENGINES)
        .collect();
    (!sanitized.is_empty()).then_some(sanitized)
}

fn sanitize_engine(raw: WebSearchEngine) -> Option<WebSearchEngine> {
    let id = raw.id.trim();
    let name = raw.name.trim();
    let keyword = raw.keyword.trim();
    let url_template = normalize_http_scheme(raw.url_template.trim());
    let icon_key = raw.icon_key.trim();
    let accent_hex = raw.accent_hex.trim();

    if id.is_empty() || name.is_empty() {
        return None;
    }
    if [id, name, keyword, icon_key, accent_hex]
        .iter()
        .any(|field| field.chars().any(char::is_control))
    {
        return None;
    }
    if keyword.chars().any(char::is_whitespace) {
        return None;
    }
    if !is_allowed_search_url_template(&url_template) {
        return None;
    }
    Some(WebSearchEngine {
        id: id.to_owned(),
        name: name.to_owned(),
        keyword: keyword.to_owned(),
        url_template,
        icon_key: icon_key.to_owned(),
        accent_hex: accent_hex.to_owned(),
        is_fallback: raw.is_fallback,
    })
}

fn split_keyword(input: &str) -> (&str, &str) {
    match input.split_once(char::is_whitespace) {
        Some((keyword, rest)) => (keyword, rest.trim()),
        None => (input, ""),
    }
}

fn trigger_kind(engine: &WebSearchEngine) -> TriggerKind {
    match engine.id.to_ascii_lowercase().as_str() {
        "google" => TriggerKind::WebGoogle,
        "duckduckgo" => TriggerKind::WebDuckDuckGo,
        "github" => TriggerKind::WebGitHub,
        "wikipedia" => TriggerKind::WebWiki,
        "youtube" => TriggerKind::WebYoutube,
        _ => match engine.keyword.to_ascii_lowercase().as_str() {
            "gg" => TriggerKind::WebGoogle,
            "ddg" => TriggerKind::WebDuckDuckGo,
            "gh" => TriggerKind::WebGitHub,
            "wiki" => TriggerKind::WebWiki,
            "yt" => TriggerKind::WebYoutube,
            _ => TriggerKind::WebCustom,
        },
    }
}

fn badge_for(engine: &WebSearchEngine) -> TriggerBadge {
    TriggerBadge {
        kind: trigger_kind(engine),
        keyword: engine.keyword.clone(),
        label: engine.name.clone(),
        icon_key: engine.icon_key.clone(),
        accent_hex: engine.accent_hex.clone(),
        placeholder: format!("Search {}", engine.name),
        plugin_id: None,
    }
}

fn web_item(engine: &WebSearchEngine, query: &str, url: &str, score: i64) -> SearchItem {
    let title = if query.is_empty() {
        format!("Search {}", engine.name)
    } else {
        format!("Search {} for {query}", engine.name)
    };
    SearchItem {
        id: format!("web:{}:{query}", engine.id),
        title,
        subtitle: url.to_string(),
        kind: ItemKind::WebSearch,
        icon_key: engine.icon_key.clone(),
        path: None,
        preview_text: None,
        badge: None,
        autocomplete: None,
        score,
        primary_action: ItemAction::OpenUrl {
            url: url.to_string(),
        },
        secondary_actions: vec![NamedAction {
            id: format!("copy-url:{}", engine.id),
            label: "Copy URL".to_string(),
            shortcut_hint: String::new(),
            action: ItemAction::CopyText {
                text: url.to_string(),
            },
            icon_key: None,
        }],
        control: None,
    }
}

#[cfg(test)]
mod tests;
