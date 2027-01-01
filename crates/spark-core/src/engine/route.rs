use crate::model::{PluginTriggerMeta, TriggerBadge, TriggerKind};

#[derive(Clone, Copy)]
pub(super) enum QueryRoute {
    Clipboard,
    Browse,
    FileSearch,
    Plugin,
    Web,
    Global,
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

pub(super) fn split_first_token(input: &str) -> (&str, &str) {
    match input.split_once(char::is_whitespace) {
        Some((keyword, rest)) => (keyword, rest.trim()),
        None => (input, ""),
    }
}

pub(super) fn terms_after_keyword(input: &str, keyword: &str) -> String {
    let (first, rest) = split_first_token(input);
    if first.eq_ignore_ascii_case(keyword) {
        rest.to_string()
    } else {
        input.to_string()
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
