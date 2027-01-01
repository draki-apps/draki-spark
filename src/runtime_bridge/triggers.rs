use std::sync::Mutex;

use spark_core::{AsyncPluginProvider, PluginTriggerMeta, SpotlightConflictStatus};

use super::types::{HotkeyView, tone_for_accent_hex};

pub(in crate::runtime_bridge) fn lock_mutex<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().expect("spark mutex poisoned")
}

pub(in crate::runtime_bridge) fn view_from_status(status: SpotlightConflictStatus) -> HotkeyView {
    let wants_cmd_space = status.active_hotkey.eq_ignore_ascii_case("Cmd+Space");
    HotkeyView {
        spotlight_conflict: status.input_source_conflict
            || (wants_cmd_space && status.macos_spotlight_enabled),
        spotlight_disabled_by_spark: status.spotlight_disabled_by_spark,
        hotkey_guidance: status.guidance,
        show_onboarding: cfg!(target_os = "macos") && status.needs_onboarding,
        active_hotkey: status.active_hotkey,
    }
}

/// Pill metadata for one typed trigger. Plugin rows come from manifest triggers and aliases.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TriggerPresentation {
    pub kind: String,
    pub label: String,
    pub keyword: String,
    pub placeholder: String,
    pub icon_key: String,
    pub tone: String,
}

/// Resolves the launcher pill for `query` from core triggers, then `hub.static_triggers()`.
pub fn lookup_trigger_meta(query: &str) -> TriggerPresentation {
    resolve_trigger(query, &super::launcher::install().hub.static_triggers())
}

pub(crate) fn resolve_trigger(query: &str, triggers: &[PluginTriggerMeta]) -> TriggerPresentation {
    let trimmed = query.trim_start();
    if trimmed.is_empty() {
        return none_trigger();
    }
    if trimmed.starts_with('/') || trimmed.starts_with('~') {
        let keyword = if trimmed.starts_with('~') { "~" } else { "/" };
        return row(
            "files",
            "Files",
            keyword,
            "Search files and folders",
            "folder",
            "orange",
        );
    }
    if trimmed.starts_with('\'') {
        return row(
            "marks",
            "Marks",
            "'",
            "Filter marks or press Enter to jump…",
            "bookmark",
            "orange",
        );
    }
    let (head, rest) = trimmed
        .split_once(char::is_whitespace)
        .unwrap_or((trimmed, ""));
    if head.eq_ignore_ascii_case("f") && !rest.trim().is_empty() {
        return row("files", "Files", head, "Search files", "folder", "orange");
    }
    core_trigger(head)
        .or_else(|| plugin_trigger(head, triggers))
        .unwrap_or_else(none_trigger)
}

fn core_trigger(keyword: &str) -> Option<TriggerPresentation> {
    let spec = match keyword.to_ascii_lowercase().as_str() {
        "gg" => "google|Google|Search Google|google|blue",
        "ddg" => "duckduckgo|DuckDuckGo|Search DuckDuckGo|duckduckgo|orange",
        "gh" => "github|GitHub|Search GitHub|github|neutral",
        "wiki" => "wiki|Wiki|Search Wikipedia|wiki|neutral",
        "yt" | "youtube" => "youtube|YouTube|Search YouTube|youtube|red",
        "cb" => "clipboard|Clipboard|Search clipboard history|clipboard|green",
        "buf" => "buffer|Buffer|Filter buffered files|stack|orange",
        "mk" => "marks|Marks|Filter marks or press Enter to jump…|bookmark|orange",
        _ => return None,
    };
    let mut parts = spec.split('|');
    Some(row(
        parts.next()?,
        parts.next()?,
        keyword,
        parts.next()?,
        parts.next()?,
        parts.next()?,
    ))
}

fn plugin_trigger(keyword: &str, triggers: &[PluginTriggerMeta]) -> Option<TriggerPresentation> {
    let meta = triggers
        .iter()
        .find(|meta| meta.trigger.eq_ignore_ascii_case(keyword))?;
    let placeholder = if meta.placeholder.trim().is_empty() {
        default_placeholder()
    } else {
        meta.placeholder.clone()
    };
    let icon_key = if meta.icon_key.trim().is_empty() {
        "plugin"
    } else {
        meta.icon_key.as_str()
    };
    Some(row(
        &plugin_kind(&meta.plugin_id, &meta.trigger),
        &meta.name,
        keyword,
        &placeholder,
        icon_key,
        tone_for_accent_hex(&meta.accent_hex),
    ))
}

fn plugin_kind(plugin_id: &str, trigger: &str) -> String {
    let normalized = normalize_kind(plugin_id);
    if !normalized.is_empty() && !is_reserved_kind(&normalized) {
        return normalized;
    }
    let from_trigger = normalize_kind(trigger);
    if !from_trigger.is_empty() && !is_reserved_kind(&from_trigger) {
        return from_trigger;
    }
    if normalized.is_empty() {
        "plugin".to_string()
    } else {
        normalized
    }
}

fn normalize_kind(value: &str) -> String {
    let mut kind = String::new();
    let mut dash = false;
    for ch in value.chars() {
        if ch.is_ascii_alphanumeric() {
            if dash {
                kind.push('-');
                dash = false;
            }
            kind.push(ch.to_ascii_lowercase());
        } else if !kind.is_empty() {
            dash = true;
        }
    }
    kind
}

fn is_reserved_kind(kind: &str) -> bool {
    matches!(
        kind,
        "none"
            | "google"
            | "duckduckgo"
            | "github"
            | "wiki"
            | "youtube"
            | "files"
            | "clipboard"
            | "marks"
    )
}

fn row(
    kind: &str,
    label: &str,
    keyword: &str,
    placeholder: &str,
    icon_key: &str,
    tone: &str,
) -> TriggerPresentation {
    TriggerPresentation {
        kind: kind.to_string(),
        label: label.to_string(),
        keyword: keyword.to_string(),
        placeholder: placeholder.to_string(),
        icon_key: icon_key.to_string(),
        tone: tone.to_string(),
    }
}

fn none_trigger() -> TriggerPresentation {
    TriggerPresentation {
        kind: "none".into(),
        label: String::new(),
        keyword: String::new(),
        placeholder: default_placeholder(),
        icon_key: String::new(),
        tone: String::new(),
    }
}

fn default_placeholder() -> String {
    "Search apps, files, math, or gg · ddg · gpt · gh · cb · /".to_string()
}
