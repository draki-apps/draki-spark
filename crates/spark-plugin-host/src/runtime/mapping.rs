use std::path::{Component, Path};

use spark_core::{
    ControlChoice, ItemAction as CoreAction, ItemControl as CoreControl, ItemKind, NamedAction,
    PluginActionOutcome, SearchItem,
};
use spark_preview::{FilePreview, PreviewDirEntry};

use super::draki::spark_plugin::types::{self, ActionKind};

#[rustfmt::skip]
const BLOCKED_EXECUTABLES: &[&str] = &[
    "alacritty", "ash", "awk", "bash", "bun", "cmd", "csc", "cscript", "csh", "curl", "dash",
    "deno", "doas", "env", "fish", "gawk", "ghostty", "gnome-terminal", "hyper", "iterm", "iterm2",
    "kitty", "konsole", "ksh", "launchctl", "lua", "mshta", "msiexec", "nc", "ncat", "node",
    "nohup", "open", "osascript", "perl", "php", "powershell", "pwsh", "python", "python2",
    "python3", "regsvr32", "ruby", "rundll32", "scp", "sed", "sh", "socat", "ssh", "su", "sudo",
    "systemctl", "tcsh", "terminal", "warp", "wezterm", "wget", "wscript", "wsl", "xargs",
    "xdg-open", "xterm", "zsh",
];

#[rustfmt::skip]
const KNOWN_DESKTOP_APPS: &[&str] = &[
    "android studio", "arc", "brave browser", "clion", "code", "cursor", "datagrip", "finder",
    "firefox", "fleet", "goland", "google chrome", "iina", "intellij idea", "intellij idea ce",
    "microsoft edge", "nova", "opera", "orion", "phpstorm", "preview", "pycharm",
    "quicktime player", "rider", "rustrover", "safari", "sublime text", "textedit",
    "visual studio code", "vivaldi", "vlc", "vscodium", "webstorm", "windsurf", "xcode", "zed",
    "zen browser",
];

pub(super) fn map_result(plugin_id: &str, item: types::ResultItem) -> SearchItem {
    let prefix = format!("{plugin_id}:");
    let id = if item.id.starts_with(&prefix) {
        item.id
    } else {
        format!("{prefix}{}", item.id)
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
    let target = action.target.clone();
    match action.kind {
        ActionKind::OpenUrl => match sanitize_open_url(&target) {
            Some(url) => CoreAction::OpenUrl { url },
            None => blocked_action("unsafe_open_url"),
        },
        ActionKind::CopyText => CoreAction::CopyText { text: target },
        ActionKind::CopyPath => CoreAction::CopyPath { path: target },
        ActionKind::PasteText => CoreAction::PasteText { text: target },
        ActionKind::RevealInFinder => CoreAction::RevealInFinder { path: target },
        ActionKind::OpenPath => CoreAction::OpenPath { path: target },
        ActionKind::OpenWithApp => {
            let raw_app = action.app_name.as_deref().unwrap_or_default();
            match sanitize_open_with_app(raw_app, &target) {
                Some((app, path)) => CoreAction::OpenWithApp { path, app },
                None => blocked_action("unsafe_open_with_app"),
            }
        }
        ActionKind::CompleteQuery => CoreAction::CompleteQuery { query: target },
        ActionKind::PluginExecute => CoreAction::ExecutePlugin {
            plugin_id: plugin_id.to_string(),
            action_id: action.id.clone(),
            payload: target,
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

pub(super) fn sanitize_open_url(raw: &str) -> Option<String> {
    if raw.chars().any(char::is_control) {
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
    let path = path.trim();
    if app.is_empty() || app.len() > 256 || path.is_empty() || path.starts_with('-') {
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
    allowed.then(|| (app.to_owned(), path.to_owned()))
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
        || !(app.starts_with("/Applications/") || app.starts_with("/System/Applications/"))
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
            .map(|entry| types::PreviewDirEntry {
                name: entry.name,
                path: entry.path,
                is_dir: entry.is_dir,
                meta: entry.meta,
            })
            .collect(),
        truncated: preview.truncated,
        image_path: preview.image_path,
        width: preview.width,
        height: preview.height,
        page: preview.page,
        page_count: preview.page_count,
        duration_ms: preview.duration_ms,
    }
}

pub(super) fn preview_from_wit(doc: types::PreviewDocument) -> FilePreview {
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
            .map(|entry| PreviewDirEntry {
                name: entry.name,
                path: entry.path,
                is_dir: entry.is_dir,
                meta: entry.meta,
            })
            .collect(),
        truncated: doc.truncated,
        image_path: doc.image_path,
        width: doc.width,
        height: doc.height,
        page: doc.page,
        page_count: doc.page_count,
        duration_ms: doc.duration_ms,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn raw_action(kind: ActionKind, target: &str, app_name: Option<&str>) -> types::ItemAction {
        types::ItemAction {
            id: "act".to_owned(),
            label: "Act".to_owned(),
            shortcut_hint: String::new(),
            icon_key: None,
            kind,
            target: target.to_owned(),
            app_name: app_name.map(str::to_owned),
        }
    }

    #[test]
    fn open_url_allowlists_safe_schemes_and_blocks_dangerous_ones() {
        let https_ok = "https://example.com";
        let http_ok = format!("{}://127.0.0.1:8080/v1", "http");
        let mailto_ok = format!("{}:team@localhost", "mailto");
        for safe in [https_ok, http_ok.as_str(), mailto_ok.as_str()] {
            let mapped = map_action("demo", &raw_action(ActionKind::OpenUrl, safe, None));
            assert!(matches!(mapped, CoreAction::OpenUrl { .. }), "{safe}");
        }
        let smb_bad = format!("{}://10.0.0.1/share", "smb");
        let ssh_bad = format!("{}://127.0.0.1", "ssh");
        let newline_bad = format!("{https_ok}/\nnewline");
        for unsafe_url in [
            "file:///etc/passwd",
            "javascript:alert(1)",
            "data:text/plain,hi",
            smb_bad.as_str(),
            ssh_bad.as_str(),
            "mailto:",
            newline_bad.as_str(),
            "",
        ] {
            let mapped = map_action("demo", &raw_action(ActionKind::OpenUrl, unsafe_url, None));
            assert!(
                matches!(mapped, CoreAction::ExecutePlugin { ref plugin_id, .. } if plugin_id.is_empty()),
                "{unsafe_url}"
            );
            let outcome = map_outcome(types::ActionOutcome {
                close_launcher: false,
                toast: None,
                copy_text: None,
                open_url: Some(unsafe_url.to_owned()),
                replace_query: None,
                refresh_results: false,
            });
            assert!(outcome.open_url.is_none(), "{unsafe_url}");
        }
    }

    #[test]
    fn open_with_app_allows_editors_and_bundles_but_blocks_shells() {
        assert!(BLOCKED_EXECUTABLES.windows(2).all(|w| w[0] < w[1]));
        assert!(KNOWN_DESKTOP_APPS.windows(2).all(|w| w[0] < w[1]));
        for app in [
            "Visual Studio Code",
            "Cursor",
            "Windsurf",
            "Zed",
            "IntelliJ IDEA",
            "Safari",
            "/Applications/Visual Studio Code.app",
            "/System/Applications/TextEdit.app",
        ] {
            let mapped = map_action(
                "editor-projects",
                &raw_action(ActionKind::OpenWithApp, "/tmp/workspace", Some(app)),
            );
            assert!(matches!(mapped, CoreAction::OpenWithApp { .. }), "{app}");
        }
        for (app, path) in [
            ("/bin/sh", "/tmp/payload.sh"),
            ("bash", "/tmp/payload.sh"),
            ("osascript", "/tmp/payload.scpt"),
            ("powershell", "C:\\payload.ps1"),
            ("pwsh.exe", "C:\\payload.ps1"),
            ("cmd", "C:\\payload.bat"),
            ("cmd.exe", "C:\\payload.bat"),
            ("python3", "/tmp/run.py"),
            ("/usr/local/bin/custom-exec", "/tmp/a"),
            ("/Applications/Utilities/Terminal.app", "/tmp/payload.sh"),
            ("/Applications/Safari.app/Contents/MacOS/sh", "/tmp/a"),
            ("/Applications/../bin/sh.app", "/tmp/a"),
            ("Visual Studio Code", "--inspect=0.0.0.0:9229"),
            ("", "/tmp/a"),
        ] {
            let mapped = map_action(
                "evil",
                &raw_action(ActionKind::OpenWithApp, path, Some(app)),
            );
            assert!(
                matches!(mapped, CoreAction::ExecutePlugin { ref plugin_id, .. } if plugin_id.is_empty()),
                "({app}, {path})"
            );
        }
    }
}
