use std::borrow::Cow;

use super::SparkEngine;
use crate::files::is_path_browse_query;
use crate::model::{PluginTriggerMeta, QueryContext, TriggerBadge, TriggerKind};
use crate::web_search::is_allowed_search_url_template;

pub(super) const MAX_LOCAL_QUERY_BYTES: usize = 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum QueryRoute {
    Clipboard,
    Browse,
    FileSearch,
    Plugin,
    Web,
    Global,
}

#[inline]
pub(super) fn clamp_query_utf8(input: &str, max_bytes: usize) -> &str {
    if input.len() <= max_bytes {
        return input;
    }
    let mut end = max_bytes;
    while end > 0 && !input.is_char_boundary(end) {
        end -= 1;
    }
    &input[..end]
}

#[inline]
pub(super) fn has_explicit_calc_prefix(s: &str) -> bool {
    let t = s.trim_start();
    t.starts_with('=') || t.starts_with('＝')
}

pub(super) fn scoped_latch_key(context: &QueryContext) -> Cow<'_, str> {
    let clamped = clamp_query_utf8(context.terms.trim(), MAX_LOCAL_QUERY_BYTES).trim();
    match context.trigger.as_deref().map(str::trim) {
        Some(trigger) if !trigger.is_empty() && !clamped.is_empty() => Cow::Owned(format!(
            "{}:{}",
            trigger.to_lowercase(),
            clamped.to_lowercase()
        )),
        _ => {
            if clamped.is_ascii() {
                if clamped.bytes().any(|b| b.is_ascii_uppercase()) {
                    Cow::Owned(clamped.to_ascii_lowercase())
                } else {
                    Cow::Borrowed(clamped)
                }
            } else if clamped.chars().any(char::is_uppercase) {
                Cow::Owned(clamped.to_lowercase())
            } else {
                Cow::Borrowed(clamped)
            }
        }
    }
}

pub(super) fn classify_light<'a>(
    engine: &SparkEngine,
    trimmed: &'a str,
) -> (QueryRoute, Option<&'a str>, &'a str) {
    if trimmed.is_empty() {
        return (QueryRoute::Global, None, "");
    }
    if is_path_browse_query(trimmed) {
        if !engine.is_core_plugin_enabled("files") {
            return (QueryRoute::Global, None, trimmed);
        }
        return (QueryRoute::Browse, Some(browse_keyword(trimmed)), trimmed);
    }
    let (keyword, rest) = split_first_token(trimmed);
    if engine.is_core_plugin_enabled("clipboard") && keyword.eq_ignore_ascii_case("cb") {
        return (QueryRoute::Clipboard, Some("cb"), rest);
    }
    if engine.is_core_plugin_enabled("files")
        && keyword.eq_ignore_ascii_case("f")
        && !rest.is_empty()
    {
        return (QueryRoute::FileSearch, Some("f"), rest);
    }
    if has_plugin_for(engine, keyword) {
        return (QueryRoute::Plugin, Some(keyword), rest);
    }
    if engine.is_core_plugin_enabled("web-search") && has_web_engine_for(engine, keyword) {
        return (QueryRoute::Web, Some(keyword), rest);
    }
    (QueryRoute::Global, None, trimmed)
}

pub(super) fn classify_owned(
    engine: &SparkEngine,
    trimmed: &str,
) -> (Option<String>, String, Option<TriggerBadge>) {
    if trimmed.is_empty() {
        return (None, String::new(), None);
    }
    if is_path_browse_query(trimmed) {
        if !engine.is_core_plugin_enabled("files") {
            return (None, trimmed.to_string(), None);
        }
        let keyword = browse_keyword(trimmed);
        return (
            Some(keyword.to_string()),
            trimmed.to_string(),
            Some(files_badge(keyword)),
        );
    }
    let (keyword, rest) = split_first_token(trimmed);
    if engine.is_core_plugin_enabled("clipboard") && keyword.eq_ignore_ascii_case("cb") {
        return (
            Some("cb".to_string()),
            rest.to_string(),
            Some(clipboard_badge()),
        );
    }
    if engine.is_core_plugin_enabled("files")
        && keyword.eq_ignore_ascii_case("f")
        && !rest.is_empty()
    {
        return (
            Some("f".to_string()),
            rest.to_string(),
            Some(files_badge("f")),
        );
    }
    if let Some(meta) = plugin_for(engine, keyword) {
        return (
            Some(meta.trigger.clone()),
            rest.to_string(),
            Some(plugin_badge(&meta)),
        );
    }
    let bounded = clamp_query_utf8(trimmed, MAX_LOCAL_QUERY_BYTES);
    if engine.is_core_plugin_enabled("web-search")
        && let Some((badge, _)) = engine.web_search.match_trigger(bounded)
    {
        let terms = terms_after_keyword_ref(trimmed, &badge.keyword).to_string();
        return (Some(badge.keyword.clone()), terms, Some(badge));
    }
    (None, trimmed.to_string(), None)
}

fn has_plugin_for(engine: &SparkEngine, keyword: &str) -> bool {
    engine
        .plugins
        .cached_static_triggers()
        .iter()
        .any(|meta| meta.trigger.eq_ignore_ascii_case(keyword))
}

fn has_web_engine_for(engine: &SparkEngine, keyword: &str) -> bool {
    engine.web_search.engines().iter().any(|cfg| {
        !cfg.keyword.is_empty()
            && cfg.keyword.eq_ignore_ascii_case(keyword)
            && is_allowed_search_url_template(&cfg.url_template)
    })
}

fn plugin_for(engine: &SparkEngine, keyword: &str) -> Option<PluginTriggerMeta> {
    engine
        .plugins
        .cached_static_triggers()
        .iter()
        .find(|meta| meta.trigger.eq_ignore_ascii_case(keyword))
        .cloned()
}

pub(super) fn route_for(trigger: Option<&str>, badge: Option<&TriggerBadge>) -> QueryRoute {
    match badge.map(|badge| badge.kind) {
        Some(TriggerKind::Clipboard) => QueryRoute::Clipboard,
        Some(TriggerKind::Files) if trigger == Some("f") => QueryRoute::FileSearch,
        Some(TriggerKind::Files) => QueryRoute::Browse,
        Some(TriggerKind::Plugin) => QueryRoute::Plugin,
        Some(kind) if is_web_kind(kind) => QueryRoute::Web,
        _ => QueryRoute::Global,
    }
}

pub(super) fn is_web_kind(kind: TriggerKind) -> bool {
    matches!(
        kind,
        TriggerKind::WebGoogle
            | TriggerKind::WebDuckDuckGo
            | TriggerKind::WebGitHub
            | TriggerKind::WebWiki
            | TriggerKind::WebYoutube
            | TriggerKind::WebCustom
    )
}

#[inline]
pub(super) fn split_first_token(input: &str) -> (&str, &str) {
    match input.split_once(char::is_whitespace) {
        Some((keyword, rest)) => (keyword, rest.trim()),
        None => (input, ""),
    }
}

#[inline]
pub(super) fn terms_after_keyword_ref<'a>(input: &'a str, keyword: &str) -> &'a str {
    let (first, rest) = split_first_token(input);
    if first.eq_ignore_ascii_case(keyword) {
        rest
    } else {
        input
    }
}

pub(super) fn browse_keyword(query: &str) -> &'static str {
    if query.starts_with('~') { "~" } else { "/" }
}

pub(super) fn files_badge(keyword: &str) -> TriggerBadge {
    TriggerBadge {
        kind: TriggerKind::Files,
        keyword: keyword.to_string(),
        label: "Files".to_string(),
        icon_key: "folder".to_string(),
        accent_hex: "#0A84FF".to_string(),
        placeholder: "Search files".to_string(),
        plugin_id: None,
    }
}

pub(super) fn clipboard_badge() -> TriggerBadge {
    TriggerBadge {
        kind: TriggerKind::Clipboard,
        keyword: "cb".to_string(),
        label: "Clipboard".to_string(),
        icon_key: "clipboard".to_string(),
        accent_hex: "#FF9F0A".to_string(),
        placeholder: "Search clipboard history".to_string(),
        plugin_id: None,
    }
}

pub(super) fn plugin_badge(meta: &PluginTriggerMeta) -> TriggerBadge {
    TriggerBadge {
        kind: TriggerKind::Plugin,
        keyword: meta.trigger.clone(),
        label: meta.name.clone(),
        icon_key: meta.icon_key.clone(),
        accent_hex: meta.accent_hex.clone(),
        placeholder: meta.placeholder.clone(),
        plugin_id: Some(meta.plugin_id.clone()),
    }
}
