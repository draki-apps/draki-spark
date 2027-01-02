use std::path::{Component, Path};

use spark_core::{
    ControlChoice, ItemAction as CoreAction, ItemControl as CoreControl, ItemKind, NamedAction,
    PluginActionOutcome, SearchItem,
};
use spark_preview::{FilePreview, PreviewDirEntry};

use super::draki::spark_plugin::types::{self, ActionKind};

const MAX_SECONDARY_ACTIONS: usize = 32;
const MAX_CONTROL_CHOICES: usize = 64;
const MAX_PREVIEW_ENTRIES: usize = 1_000;
const MAX_OPEN_URL_BYTES: usize = 8_192;
const MAX_ACTION_PATH_BYTES: usize = 4_096;

#[rustfmt::skip]
pub(super) const BLOCKED_EXECUTABLES: &[&str] = &[
    "alacritty", "ash", "awk", "bash", "bun", "cmd", "csc", "cscript", "csh", "curl", "dash",
    "deno", "doas", "env", "fish", "gawk", "ghostty", "gnome-terminal", "hyper", "iterm", "iterm2",
    "kitty", "konsole", "ksh", "launchctl", "lua", "mshta", "msiexec", "nc", "ncat", "node",
    "nohup", "open", "osascript", "perl", "php", "powershell", "pwsh", "python", "python2",
    "python3", "regsvr32", "ruby", "rundll32", "scp", "sed", "sh", "socat", "ssh", "su", "sudo",
    "systemctl", "tcsh", "terminal", "warp", "wezterm", "wget", "wscript", "wsl", "xargs",
    "xdg-open", "xterm", "zsh",
];

#[rustfmt::skip]
pub(super) const KNOWN_DESKTOP_APPS: &[&str] = &[
    "android studio", "arc", "brave browser", "clion", "code", "cursor", "datagrip", "finder",
    "firefox", "fleet", "goland", "google chrome", "iina", "intellij idea", "intellij idea ce",
    "microsoft edge", "nova", "opera", "orion", "phpstorm", "preview", "pycharm",
    "quicktime player", "rider", "rustrover", "safari", "sublime text", "textedit",
    "visual studio code", "vivaldi", "vlc", "vscodium", "webstorm", "windsurf", "xcode", "zed",
    "zen browser",
];

fn has_plugin_prefix(item_id: &str, plugin_id: &str) -> bool {
    item_id.starts_with(plugin_id) && item_id.as_bytes().get(plugin_id.len()) == Some(&b':')
}

pub(super) fn map_result(plugin_id: &str, item: types::ResultItem) -> SearchItem {
    let id = if has_plugin_prefix(&item.id, plugin_id) {
        item.id
    } else {
        let mut prefixed = String::with_capacity(plugin_id.len() + 1 + item.id.len());
        prefixed.push_str(plugin_id);
        prefixed.push(':');
        prefixed.push_str(&item.id);
        prefixed
    };
    SearchItem {
        id,
        title: item.title,
        subtitle: item.subtitle,
        kind: ItemKind::Plugin,
        icon_key: item.icon_key,
        path: item.path,
        preview_text: item.preview_text,
        badge: item.badge,
        autocomplete: item.autocomplete,
        score: item.score,
        primary_action: map_action(plugin_id, &item.primary_action),
        secondary_actions: item
            .secondary_actions
            .iter()
            .take(MAX_SECONDARY_ACTIONS)
            .map(|action| NamedAction {
                id: action.id.clone(),
                label: action.label.clone(),
                shortcut_hint: action.shortcut_hint.clone(),
                icon_key: action_icon(action),
                action: map_action(plugin_id, action),
            })
            .collect(),
        control: item
            .control
            .as_ref()
            .map(|control| map_control(plugin_id, control)),
    }
}

pub(super) fn map_action(plugin_id: &str, action: &types::ItemAction) -> CoreAction {
    let target = action.target.as_str();
    match action.kind {
        ActionKind::OpenUrl => match sanitize_open_url(target) {
            Some(url) => CoreAction::OpenUrl { url },
            None => blocked_action("unsafe_open_url"),
        },
        ActionKind::CopyText => CoreAction::CopyText {
            text: target.to_owned(),
        },
        ActionKind::CopyPath => match sanitize_action_path(target) {
            Some(path) => CoreAction::CopyPath { path },
            None => blocked_action("unsafe_copy_path"),
        },
        ActionKind::PasteText => CoreAction::PasteText {
            text: target.to_owned(),
        },
        ActionKind::RevealInFinder => match sanitize_action_path(target) {
            Some(path) => CoreAction::RevealInFinder { path },
            None => blocked_action("unsafe_reveal_path"),
        },
        ActionKind::OpenPath => match sanitize_action_path(target) {
            Some(path) => CoreAction::OpenPath { path },
            None => blocked_action("unsafe_open_path"),
        },
        ActionKind::OpenWithApp => {
            let raw_app = action.app_name.as_deref().unwrap_or_default();
            match sanitize_open_with_app(raw_app, target) {
                Some((app, path)) => CoreAction::OpenWithApp { path, app },
                None => blocked_action("unsafe_open_with_app"),
            }
        }
        ActionKind::CompleteQuery => CoreAction::CompleteQuery {
            query: target.to_owned(),
        },
        ActionKind::PluginExecute => CoreAction::ExecutePlugin {
            plugin_id: plugin_id.to_string(),
            action_id: action.id.clone(),
            payload: target.to_owned(),
        },
    }
}

pub(super) fn map_outcome(outcome: types::ActionOutcome) -> PluginActionOutcome {
    PluginActionOutcome {
        close_launcher: outcome.close_launcher,
        toast: outcome.toast,
        copy_text: outcome.copy_text,
        open_url: outcome.open_url.and_then(|url| sanitize_open_url(&url)),
        replace_query: outcome.replace_query,
        refresh_results: outcome.refresh_results,
    }
}

fn blocked_action(reason: &str) -> CoreAction {
    CoreAction::ExecutePlugin {
        plugin_id: String::new(),
        action_id: reason.to_owned(),
        payload: String::new(),
    }
}

pub(super) fn sanitize_action_path(raw: &str) -> Option<String> {
    if raw.len() > MAX_ACTION_PATH_BYTES || raw.chars().any(char::is_control) {
        return None;
    }
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.starts_with('-') {
        return None;
    }
    Some(trimmed.to_owned())
}

pub(super) fn sanitize_open_url(raw: &str) -> Option<String> {
    if raw.len() > MAX_OPEN_URL_BYTES || raw.chars().any(char::is_control) {
        return None;
    }
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let parsed = url::Url::parse(trimmed).ok()?;
    let valid = match parsed.scheme() {
        "http" | "https" => parsed.host().is_some(),
        "mailto" => parsed.host().is_none() && !parsed.path().trim().is_empty(),
        _ => false,
    };
    valid.then(|| trimmed.to_owned())
}

pub(super) fn sanitize_open_with_app(app: &str, path: &str) -> Option<(String, String)> {
    if app.chars().any(char::is_control) || path.chars().any(char::is_control) {
        return None;
    }
    let app = app.trim();
    let path = sanitize_action_path(path)?;
    if app.is_empty() || app.len() > 256 {
        return None;
    }
    if Path::new(app)
        .components()
        .any(|comp| matches!(comp, Component::ParentDir))
    {
        return None;
    }
    let stem = executable_stem(app)?;
    if BLOCKED_EXECUTABLES.binary_search(&stem.as_str()).is_ok() {
        return None;
    }
    let allowed = is_known_desktop_app(app, &stem) || is_standard_app_bundle(app);
    allowed.then(|| (app.to_owned(), path))
}

fn executable_stem(app: &str) -> Option<String> {
    let tail = app.rsplit(['/', '\\']).next()?.trim();
    if tail.is_empty() {
        return None;
    }
    let lower = tail.to_ascii_lowercase();
    let stripped = [".app", ".exe", ".cmd", ".bat", ".com"]
        .iter()
        .find_map(|ext| lower.strip_suffix(ext))
        .unwrap_or(&lower)
        .trim();
    (!stripped.is_empty()).then(|| stripped.to_owned())
}

fn is_known_desktop_app(app: &str, stem: &str) -> bool {
    !app.contains('/') && !app.contains('\\') && KNOWN_DESKTOP_APPS.binary_search(&stem).is_ok()
}

fn is_standard_app_bundle(app: &str) -> bool {
    if app.contains('\\')
        || !app.starts_with("/Applications/") && !app.starts_with("/System/Applications/")
    {
        return false;
    }
    let lower = app.to_ascii_lowercase();
    lower.ends_with(".app") && !lower[..lower.len() - 4].contains(".app/")
}

pub(super) fn action_icon_key(kind: ActionKind) -> Option<String> {
    match kind {
        ActionKind::RevealInFinder => Some("finder".to_owned()),
        ActionKind::CopyText | ActionKind::CopyPath => Some("copy".to_owned()),
        ActionKind::PasteText => Some("paste".to_owned()),
        ActionKind::OpenPath => Some("folder".to_owned()),
        ActionKind::OpenWithApp => Some("app".to_owned()),
        ActionKind::OpenUrl | ActionKind::CompleteQuery | ActionKind::PluginExecute => None,
    }
}

fn action_icon(action: &types::ItemAction) -> Option<String> {
    action
        .icon_key
        .clone()
        .filter(|key| !key.is_empty())
        .or_else(|| action_icon_key(action.kind))
}

fn map_control(plugin_id: &str, control: &types::ItemControl) -> CoreControl {
    match control {
        types::ItemControl::Toggle(toggle) => CoreControl::Toggle {
            checked: toggle.checked,
            action: map_action(plugin_id, &toggle.action),
        },
        types::ItemControl::Choices(choices) => CoreControl::Choices {
            selected: choices.selected.clone(),
            options: choices
                .options
                .iter()
                .take(MAX_CONTROL_CHOICES)
                .map(|option| ControlChoice {
                    value: option.value.clone(),
                    label: option.label.clone(),
                    action: map_action(plugin_id, &option.action),
                })
                .collect(),
        },
    }
}

pub(super) fn sort_scored(items: &mut [(i32, SearchItem)]) {
    items.sort_by(|left, right| {
        right
            .1
            .score
            .cmp(&left.1.score)
            .then_with(|| right.0.cmp(&left.0))
            .then_with(|| left.1.id.cmp(&right.1.id))
    });
}

pub(super) fn preview_to_wit(preview: FilePreview) -> types::PreviewDocument {
    let truncated = preview.truncated || preview.entries.len() > MAX_PREVIEW_ENTRIES;
    types::PreviewDocument {
        path: preview.path,
        name: preview.name,
        kind: preview.kind,
        language: preview.language,
        summary: preview.summary,
        markdown: preview.markdown,
        entries: preview
            .entries
            .into_iter()
            .take(MAX_PREVIEW_ENTRIES)
            .map(|entry| types::PreviewDirEntry {
                name: entry.name,
                path: entry.path,
                is_dir: entry.is_dir,
                meta: entry.meta,
            })
            .collect(),
        truncated,
        image_path: preview.image_path,
        width: preview.width,
        height: preview.height,
        page: preview.page,
        page_count: preview.page_count,
        duration_ms: preview.duration_ms,
    }
}

pub(super) fn preview_from_wit(doc: types::PreviewDocument) -> FilePreview {
    let truncated = doc.truncated || doc.entries.len() > MAX_PREVIEW_ENTRIES;
    FilePreview {
        path: doc.path,
        name: doc.name,
        kind: doc.kind,
        language: doc.language,
        summary: doc.summary,
        markdown: doc.markdown,
        entries: doc
            .entries
            .into_iter()
            .take(MAX_PREVIEW_ENTRIES)
            .map(|entry| PreviewDirEntry {
                name: entry.name,
                path: entry.path,
                is_dir: entry.is_dir,
                meta: entry.meta,
            })
            .collect(),
        truncated,
        image_path: doc.image_path,
        width: doc.width,
        height: doc.height,
        page: doc.page,
        page_count: doc.page_count,
        duration_ms: doc.duration_ms,
    }
}

#[cfg(test)]
#[path = "mapping_tests.rs"]
mod tests;
