//! Pure target inference and display formatting for global single-letter marks.

use std::path::Path;

use spark_core::{ItemAction, ItemKind, MarkEntry, MarkKind, MarkStore, NamedAction, SearchItem};

use super::browse::expand_browse_path;
use super::mapping::map_item;
use super::marks::{MARKS_PLUGIN_ID, get_mark, list_marks};
use super::runtime::RUNTIME;
use super::types::SnapshotItem;

/// Launcher display item fields used to infer whether a row can be pinned as a mark.
pub struct MarkSource<'a> {
    pub id: &'a str,
    pub title: &'a str,
    pub subtitle: &'a str,
    pub kind: &'a str,
    pub icon_key: &'a str,
    pub icon_category: &'a str,
    pub path: &'a str,
    pub autocomplete: &'a str,
    pub primary_action: &'a str,
}

/// Extracts `(label, kind, target, icon_key)` from a launcher display item when pinnable.
pub fn infer_mark_candidate(source: &MarkSource<'_>) -> Option<(String, MarkKind, String, String)> {
    if let Some(slot) = parse_mark_slot_item_id(source.id) {
        let entry = get_mark(slot)?;
        return Some((
            display_mark_label(&entry),
            entry.kind,
            entry.target,
            entry.icon_key,
        ));
    }
    if is_non_pinnable(source) {
        return None;
    }

    let lookup_item = RUNTIME
        .get()
        .and_then(|runtime| runtime.lookup(source.id))
        .map(|(_, item)| item);

    let raw_path = non_empty(source.path)
        .or_else(|| {
            lookup_item
                .as_ref()
                .and_then(|item| match &item.primary_action {
                    ItemAction::OpenPath { path } | ItemAction::OpenWithApp { path, .. } => {
                        non_empty(path)
                    }
                    _ => item.path.as_deref().and_then(non_empty),
                })
        })
        .unwrap_or_default();

    // Check `.app` bundles before `is_dir()` because macOS app bundles are directories on disk.
    if source.kind == "app" || source.icon_category == "app" || is_app_bundle(&raw_path) {
        if raw_path.is_empty() {
            return None;
        }
        let label = preferred_label(source.title, &raw_path);
        return Some((label, MarkKind::App, raw_path, "app".to_string()));
    }

    if let Some(target) = infer_dir_target(source, &raw_path) {
        let label = preferred_label(source.title, &target);
        return Some((label, MarkKind::Dir, target, "folder".to_string()));
    }

    if !raw_path.is_empty()
        && (source.kind == "file"
            || matches!(source.primary_action, "open_path" | "open_with_app")
            || Path::new(&expand_browse_path(&raw_path)).is_file())
    {
        let label = preferred_label(source.title, &raw_path);
        let icon = if source.icon_key.trim().is_empty() {
            "file".to_string()
        } else {
            source.icon_key.trim().to_string()
        };
        return Some((label, MarkKind::File, raw_path, icon));
    }

    let url = lookup_item
        .as_ref()
        .and_then(|item| match &item.primary_action {
            ItemAction::OpenUrl { url } if is_http_url(url) => Some(url.trim().to_string()),
            _ => None,
        })
        .or_else(|| infer_url_from_fields(source));
    if let Some(url) = url {
        let label = preferred_label(source.title, &url);
        let icon = match source.icon_key.trim() {
            key @ ("globe" | "bookmark" | "github" | "google" | "wiki" | "youtube") => {
                key.to_string()
            }
            _ => "globe".to_string(),
        };
        return Some((label, MarkKind::Url, url, icon));
    }

    None
}

/// Human-readable short kind badge for a [`MarkKind`].
pub fn mark_kind_label(kind: MarkKind) -> &'static str {
    match kind {
        MarkKind::Dir => "Folder",
        MarkKind::File => "File",
        MarkKind::App => "App",
        MarkKind::Url => "URL",
    }
}

/// Formats a mark's display target (`~`-shortened for paths, raw for URLs).
pub fn display_mark_target(entry: &MarkEntry) -> String {
    match entry.kind {
        MarkKind::Url => entry.target.clone(),
        MarkKind::Dir | MarkKind::File | MarkKind::App => {
            spark_core::files::shorten_home_path(&entry.target)
        }
    }
}

/// Formats a mark's display label with a clean fallback derived from target.
pub fn display_mark_label(entry: &MarkEntry) -> String {
    preferred_label(&entry.label, &entry.target)
}

pub(in crate::runtime_bridge) fn parse_mark_slot_item_id(id: &str) -> Option<char> {
    let raw = id.strip_prefix("spark-marks:slot:")?;
    parse_slot_str(raw)
}

pub(in crate::runtime_bridge) fn parse_slot_str(raw: &str) -> Option<char> {
    let mut chars = raw.trim().chars();
    let ch = chars.next()?;
    (chars.next().is_none() && MarkStore::is_valid_slot(ch)).then(|| ch.to_ascii_lowercase())
}

fn is_non_pinnable(source: &MarkSource<'_>) -> bool {
    matches!(source.kind, "calc" | "clipboard" | "system" | "setting")
        || matches!(
            source.primary_action,
            "run_system" | "copy_text" | "paste_text" | "request_os_permission"
        )
        || source.id.starts_with("spark-marks:")
        || source.id.starts_with("file-buffer:")
}

fn infer_dir_target(source: &MarkSource<'_>, raw_path: &str) -> Option<String> {
    let dir_hint = matches!(source.kind, "folder" | "directory")
        || source.icon_category == "folder"
        || source.icon_key == "folder";
    if dir_hint && !raw_path.is_empty() {
        return Some(normalize_dir_target(raw_path));
    }
    let ac = source.autocomplete.trim();
    if source.primary_action == "complete_query"
        && (ac.ends_with('/') || ac.ends_with('\\'))
        && spark_core::files::is_path_browse_query(ac)
    {
        return Some(normalize_dir_target(ac));
    }
    if !raw_path.is_empty() && Path::new(&expand_browse_path(raw_path)).is_dir() {
        return Some(normalize_dir_target(raw_path));
    }
    None
}

fn infer_url_from_fields(source: &MarkSource<'_>) -> Option<String> {
    let url_hint = source.primary_action == "open_url"
        || matches!(source.kind, "web" | "url" | "browser-tab" | "bookmark");
    for candidate in [source.path, source.subtitle, source.title] {
        let trimmed = candidate.trim();
        if is_http_url(trimmed) && (url_hint || candidate != source.title) {
            return Some(trimmed.to_string());
        }
    }
    None
}

fn normalize_dir_target(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed == "/" {
        return "/".to_string();
    }
    if trimmed == "~/" || trimmed == "~" || trimmed == "~\\" {
        return "~".to_string();
    }
    if spark_core::files::is_windows_drive_path(trimmed)
        && trimmed[2..]
            .bytes()
            .all(|byte| matches!(byte, b'/' | b'\\'))
    {
        return format!("{}:/", trimmed.as_bytes()[0] as char);
    }
    trimmed.trim_end_matches(['/', '\\']).to_string()
}

fn is_app_bundle(path: &str) -> bool {
    Path::new(path.trim())
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("app"))
}

fn is_http_url(value: &str) -> bool {
    let lower = value.trim().to_ascii_lowercase();
    lower.starts_with("https://") || lower.starts_with("http://")
}

fn non_empty(value: &str) -> Option<String> {
    let trimmed = value.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

fn preferred_label(title: &str, target: &str) -> String {
    let title = title.trim();
    if !title.is_empty() {
        return title.to_string();
    }
    let trimmed = target.trim().trim_end_matches('/');
    trimmed
        .rsplit(['/', '\\'])
        .next()
        .filter(|part| !part.is_empty())
        .unwrap_or(target.trim())
        .to_string()
}

/// Builds display-ready snapshot rows for all marks matching `filter`.
pub fn marks_snapshot_items(filter: &str) -> Vec<SnapshotItem> {
    let marks = list_marks();
    marks_result_items(&marks, filter)
        .into_iter()
        .map(map_item)
        .collect()
}

pub(in crate::runtime_bridge) fn marks_result_items(
    marks: &[MarkEntry],
    filter: &str,
) -> Vec<SearchItem> {
    if marks.is_empty() {
        return vec![mark_notice_item(
            "empty",
            "No marks pinned yet",
            "Press Esc then m + a–z on a file, folder, app, or URL to pin",
        )];
    }
    let needle = filter.trim().to_ascii_lowercase();
    let slot_needle = needle.strip_prefix('\'').unwrap_or(&needle);
    let mut matched: Vec<&MarkEntry> = marks
        .iter()
        .filter(|entry| {
            if needle.is_empty() {
                return true;
            }
            let slot_str = entry.slot.to_string();
            let quoted = format!("'{}", entry.slot);
            slot_str == slot_needle
                || quoted == needle
                || entry.label.to_ascii_lowercase().contains(&needle)
                || entry.target.to_ascii_lowercase().contains(&needle)
                || mark_kind_label(entry.kind)
                    .to_ascii_lowercase()
                    .contains(&needle)
        })
        .collect();
    if matched.is_empty() {
        return vec![mark_notice_item(
            "no_match",
            "No marks match",
            filter.trim(),
        )];
    }
    if slot_needle.len() == 1 {
        matched.sort_by_key(|entry| (entry.slot.to_string() != slot_needle, entry.slot));
    }
    matched.into_iter().map(mark_entry_to_search_item).collect()
}

fn mark_entry_to_search_item(entry: &MarkEntry) -> SearchItem {
    let label = display_mark_label(entry);
    let subtitle = display_mark_target(entry);
    let (kind, icon_key, path) = match entry.kind {
        MarkKind::Dir => (ItemKind::Directory, "folder", Some(entry.target.clone())),
        MarkKind::File => (ItemKind::File, "file", Some(entry.target.clone())),
        MarkKind::App => (ItemKind::Application, "app", Some(entry.target.clone())),
        MarkKind::Url => (ItemKind::WebSearch, "globe", None),
    };
    let chosen_icon = if entry.icon_key.trim().is_empty() {
        icon_key.to_string()
    } else {
        entry.icon_key.clone()
    };
    let slot_str = entry.slot.to_string();
    SearchItem {
        id: format!("spark-marks:slot:{slot_str}"),
        title: format!("'{slot_str}  {label}"),
        subtitle,
        kind,
        icon_key: chosen_icon,
        path,
        preview_text: Some(entry.target.clone()),
        badge: Some(mark_kind_label(entry.kind).to_string()),
        autocomplete: None,
        score: 0,
        primary_action: ItemAction::ExecutePlugin {
            plugin_id: MARKS_PLUGIN_ID.to_string(),
            action_id: "jump".to_string(),
            payload: slot_str.clone(),
        },
        secondary_actions: vec![NamedAction {
            id: "remove-mark".to_string(),
            label: format!("Remove Mark '{slot_str}"),
            shortcut_hint: "⌫".to_string(),
            icon_key: Some("trash".to_string()),
            action: ItemAction::ExecutePlugin {
                plugin_id: MARKS_PLUGIN_ID.to_string(),
                action_id: "remove".to_string(),
                payload: slot_str,
            },
        }],
        control: None,
    }
}

fn mark_notice_item(action_id: &str, title: &str, subtitle: &str) -> SearchItem {
    SearchItem {
        id: format!("{MARKS_PLUGIN_ID}:{action_id}"),
        title: title.to_string(),
        subtitle: subtitle.to_string(),
        kind: ItemKind::Plugin,
        icon_key: "bookmark".to_string(),
        path: None,
        preview_text: Some(subtitle.to_string()),
        badge: Some("Marks".to_string()),
        autocomplete: None,
        score: 0,
        primary_action: ItemAction::ExecutePlugin {
            plugin_id: MARKS_PLUGIN_ID.to_string(),
            action_id: action_id.to_string(),
            payload: String::new(),
        },
        secondary_actions: Vec::new(),
        control: None,
    }
}
