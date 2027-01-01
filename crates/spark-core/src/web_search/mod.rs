//! Keyword web-search providers and empty-result fallbacks.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::model::{ItemAction, ItemKind, NamedAction, SearchItem, TriggerBadge, TriggerKind};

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
    /// Missing, empty, invalid, and empty lists fall back to [`Self::with_defaults`].
    pub fn load_or_default(path: &Path) -> Self {
        let Ok(text) = std::fs::read_to_string(path) else {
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
            !engine.keyword.is_empty() && engine.keyword.eq_ignore_ascii_case(keyword)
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
            .filter(|engine| engine.is_fallback)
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
    if let Ok(engines) = serde_json::from_str::<Vec<WebSearchEngine>>(text) {
        return Some(engines);
    }
    if let Ok(document) = serde_json::from_str::<EngineDocument>(text) {
        return Some(document.engines);
    }
    toml::from_str::<EngineDocument>(text)
        .ok()
        .map(|document| document.engines)
}

fn split_keyword(input: &str) -> (&str, &str) {
    match input.split_once(char::is_whitespace) {
        Some((keyword, rest)) => (keyword, rest.trim()),
        None => (input, ""),
    }
}

fn apply_template(template: &str, query: &str) -> String {
    let encoded: String = url::form_urlencoded::byte_serialize(query.as_bytes()).collect();
    match template.split_once("%s") {
        Some((head, tail)) => format!("{head}{encoded}{tail}"),
        None => template.to_string(),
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
