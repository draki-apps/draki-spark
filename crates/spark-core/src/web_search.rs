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
mod tests {
    use super::*;

    fn registry() -> WebSearchRegistry {
        WebSearchRegistry::with_defaults()
    }

    fn url_of(item: &SearchItem) -> String {
        match &item.primary_action {
            ItemAction::OpenUrl { url } => url.clone(),
            other => panic!("expected OpenUrl, got {other:?}"),
        }
    }

    #[test]
    fn defaults_use_the_builtin_catalog() {
        let engines = registry().engines().to_vec();
        let ids: Vec<_> = engines.iter().map(|engine| engine.id.as_str()).collect();
        assert_eq!(
            ids,
            ["google", "duckduckgo", "github", "wikipedia", "youtube"]
        );
        assert_eq!(engines[0].keyword, "gg");
        assert_eq!(engines[0].icon_key, "google");
        assert_eq!(engines[0].accent_hex, "#4285F4");
        assert_eq!(
            engines[0].url_template,
            "https://www.google.com/search?q=%s"
        );
        assert!(engines[0].is_fallback);
        assert_eq!(engines[1].keyword, "ddg");
        assert_eq!(engines[1].icon_key, "duckduckgo");
        assert_eq!(engines[1].accent_hex, "#DE5833");
        assert!(engines[1].is_fallback);
        assert_eq!(engines[2].keyword, "gh");
        assert!(!engines[2].is_fallback);
        assert_eq!(engines[3].keyword, "wiki");
        assert_eq!(engines[3].icon_key, "wiki");
        assert_eq!(engines[3].accent_hex, "#6366F1");
        assert!(engines[3].is_fallback);
        assert_eq!(engines[4].keyword, "yt");
        assert_eq!(engines[4].accent_hex, "#FF0000");
        assert!(!engines[4].is_fallback);
    }

    #[test]
    fn bare_keywords_match_before_space() {
        let registry = registry();
        let (google, item) = registry.match_trigger("gg").unwrap();
        assert_eq!(google.kind, TriggerKind::WebGoogle);
        assert_eq!(google.keyword, "gg");
        assert_eq!(google.label, "Google");
        assert_eq!(google.icon_key, "google");
        assert_eq!(google.accent_hex, "#4285F4");
        assert_eq!(google.placeholder, "Search Google");
        assert_eq!(item.title, "Search Google");
        assert!(url_of(&item).ends_with("q="));
        assert_eq!(item.kind, ItemKind::WebSearch);

        let (google, _) = registry.match_trigger("  GG  ").unwrap();
        assert_eq!(google.kind, TriggerKind::WebGoogle);
        assert_eq!(google.keyword, "gg");

        let (duck, _) = registry.match_trigger("ddg").unwrap();
        assert_eq!(duck.kind, TriggerKind::WebDuckDuckGo);
        assert_eq!(duck.icon_key, "duckduckgo");

        assert!(registry.match_trigger("gga").is_none());
        assert!(registry.match_trigger("google").is_none());
        assert!(registry.match_trigger("   ").is_none());
    }

    #[test]
    fn encodes_the_query_and_maps_builtin_kinds() {
        let registry = registry();
        let (_, item) = registry.match_trigger("gg a b&c").unwrap();
        assert_eq!(item.title, "Search Google for a b&c");
        assert_eq!(url_of(&item), "https://www.google.com/search?q=a+b%26c");
        assert_eq!(item.subtitle, url_of(&item));
        match &item.secondary_actions[0].action {
            ItemAction::CopyText { text } => assert_eq!(text, &url_of(&item)),
            other => panic!("expected CopyText, got {other:?}"),
        }
        assert_eq!(item.secondary_actions[0].label, "Copy URL");

        assert_eq!(
            registry.match_trigger("gh tokio").unwrap().0.kind,
            TriggerKind::WebGitHub
        );
        assert_eq!(
            registry.match_trigger("wiki rust").unwrap().0.kind,
            TriggerKind::WebWiki
        );
        assert_eq!(
            registry.match_trigger("yt cats").unwrap().0.kind,
            TriggerKind::WebYoutube
        );
        let (_, youtube) = registry.match_trigger("yt cats").unwrap();
        assert_eq!(
            url_of(&youtube),
            "https://www.youtube.com/results?search_query=cats"
        );
    }

    #[test]
    fn fallback_uses_only_fallback_engines_and_the_whole_query() {
        let registry = registry();
        assert!(registry.fallback_items("   ").is_empty());
        let items = registry.fallback_items("gg rust");
        let icons: Vec<_> = items.iter().map(|item| item.icon_key.as_str()).collect();
        assert_eq!(icons, ["google", "duckduckgo", "wiki"]);
        assert!(url_of(&items[0]).contains("gg+rust"));
        assert!(items[0].title.contains("gg rust"));
        assert!(items.windows(2).all(|pair| pair[0].score > pair[1].score));

        let encoded = registry.fallback_items("a b&c");
        assert!(url_of(&encoded[0]).contains("a+b%26c"));
    }

    #[test]
    fn custom_engines_round_trip_and_invalid_files_use_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let missing = dir.path().join("missing.json");
        assert_eq!(
            WebSearchRegistry::load_or_default(&missing).engines().len(),
            5
        );

        let empty = dir.path().join("empty.json");
        std::fs::write(&empty, "  \n").unwrap();
        assert_eq!(
            WebSearchRegistry::load_or_default(&empty).engines().len(),
            5
        );

        let invalid = dir.path().join("bad.json");
        std::fs::write(&invalid, "{").unwrap();
        assert_eq!(
            WebSearchRegistry::load_or_default(&invalid).engines()[0].id,
            "google"
        );

        let blank = dir.path().join("blank.json");
        std::fs::write(&blank, "[]").unwrap();
        assert_eq!(
            WebSearchRegistry::load_or_default(&blank).engines().len(),
            5
        );

        let empty_object = dir.path().join("empty-object.json");
        std::fs::write(&empty_object, r#"{"engines":[]}"#).unwrap();
        assert_eq!(
            WebSearchRegistry::load_or_default(&empty_object)
                .engines()
                .len(),
            5
        );

        let array = dir.path().join("array.json");
        std::fs::write(
            &array,
            r##"[{"id":"custom","name":"Custom","keyword":"cstm","url_template":"https://example.com/search?q=%s","icon_key":"custom","accent_hex":"#112233","is_fallback":true}]"##,
        )
        .unwrap();
        let loaded = WebSearchRegistry::load_or_default(&array);
        assert_eq!(loaded.engines().len(), 1);
        let (badge, item) = loaded.match_trigger("cstm zig & zag").unwrap();
        assert_eq!(badge.kind, TriggerKind::WebCustom);
        assert_eq!(badge.keyword, "cstm");
        assert_eq!(url_of(&item), "https://example.com/search?q=zig+%26+zag");

        let object = dir.path().join("object.json");
        std::fs::write(
            &object,
            r##"{"engines":[{"id":"custom","name":"Object","keyword":"obj","url_template":"https://example.com/?q=%s","icon_key":"object","accent_hex":"#000000","is_fallback":false}]}"##,
        )
        .unwrap();
        let loaded = WebSearchRegistry::load_or_default(&object);
        assert_eq!(loaded.engines()[0].name, "Object");
        assert!(loaded.fallback_items("obj query").is_empty());

        let toml_path = dir.path().join("engines.toml");
        std::fs::write(
            &toml_path,
            r##"
[[engines]]
id = "custom"
name = "Toml"
keyword = "toml"
url_template = "https://example.com/t?q=%s"
icon_key = "toml"
accent_hex = "#ABCDEF"
is_fallback = true
"##,
        )
        .unwrap();
        let loaded = WebSearchRegistry::load_or_default(&toml_path);
        assert_eq!(loaded.engines()[0].keyword, "toml");
        let (badge, _) = loaded.match_trigger("TOML").unwrap();
        assert_eq!(badge.kind, TriggerKind::WebCustom);
        assert_eq!(badge.label, "Toml");
    }
}
