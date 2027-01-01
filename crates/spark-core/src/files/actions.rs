#![allow(unused_imports)]
#[allow(unused_imports)]
use std::collections::VecDeque;

use std::future::poll_fn;

use std::io::Read;

use std::path::{Component, Path, PathBuf};

use std::pin::Pin;

use std::sync::{Arc, Mutex, OnceLock};

use std::task::Poll;

use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use tokio::io::{AsyncRead, ReadBuf};

use tokio_util::sync::CancellationToken;

use crate::model::{ItemAction, ItemKind, NamedAction, SearchItem, TriggerBadge, TriggerKind};

use crate::pinyin::{MatchClass, MatchMode};

#[allow(unused_imports)]
use super::*;

pub(super) fn path_actions(path: &str) -> Vec<NamedAction> {
    if app_bundle_target(path).is_some() {
        return bundle_path_actions(path);
    }
    let is_dir = Path::new(path).is_dir();
    let vscode = detected_vscode_app();
    path_actions_with_editors(path, is_dir, vscode.as_deref())
}

pub(super) fn bundle_path_actions(path: &str) -> Vec<NamedAction> {
    vec![
        footer_action(
            "reveal-in-finder",
            "Reveal in Finder",
            "⌘R",
            "finder",
            ItemAction::RevealInFinder {
                path: path.to_owned(),
            },
        ),
        footer_action(
            "copy-path",
            "Copy Path",
            "⇧⌘C",
            "copy",
            ItemAction::CopyPath {
                path: path.to_owned(),
            },
        ),
    ]
}

pub(crate) fn path_actions_with_editors(
    path: &str,
    is_dir: bool,
    vscode_app: Option<&str>,
) -> Vec<NamedAction> {
    let mut actions = Vec::with_capacity(5);
    actions.push(footer_action(
        "reveal-in-finder",
        "Reveal in Finder",
        "⌘R",
        "finder",
        ItemAction::RevealInFinder {
            path: path.to_owned(),
        },
    ));
    let vscode = vscode_app.map(str::trim).filter(|app| !app.is_empty());
    let mut opened_terminal = false;
    if let Some(app) = vscode {
        actions.push(footer_action(
            "open-in-vscode",
            "Open in VS Code",
            String::new(),
            "vscode",
            ItemAction::OpenWithApp {
                path: path.to_owned(),
                app: app.to_owned(),
            },
        ));
    } else if is_dir {
        actions.push(terminal_action(path));
        opened_terminal = true;
    }
    let short = shorten_home_path(path);
    if short != path {
        push_slot(
            &mut actions,
            footer_action(
                "copy-path",
                "Copy Path",
                "⇧⌘C",
                "copy",
                ItemAction::CopyText { text: short },
            ),
        );
        push_slot(
            &mut actions,
            footer_action(
                "copy-absolute-path",
                "Copy Absolute Path",
                String::new(),
                "copy-absolute",
                ItemAction::CopyPath {
                    path: path.to_owned(),
                },
            ),
        );
    } else {
        push_slot(
            &mut actions,
            footer_action(
                "copy-path",
                "Copy Path",
                "⇧⌘C",
                "copy",
                ItemAction::CopyPath {
                    path: path.to_owned(),
                },
            ),
        );
    }
    push_slot(
        &mut actions,
        footer_action(
            "copy-name",
            "Copy Name",
            String::new(),
            "filename",
            ItemAction::CopyText {
                text: file_name_of(path),
            },
        ),
    );
    if is_dir && !opened_terminal {
        push_slot(&mut actions, terminal_action(path));
    }
    actions.truncate(5);
    actions
}

pub(super) fn push_slot(actions: &mut Vec<NamedAction>, action: NamedAction) {
    if !(actions.len() < 5) {
        return;
    }
    actions.push(action);
}

pub(super) fn terminal_action(path: &str) -> NamedAction {
    footer_action(
        "open-in-terminal",
        "Open in Terminal",
        String::new(),
        "terminal",
        ItemAction::OpenWithApp {
            path: path.to_owned(),
            app: terminal_app().to_owned(),
        },
    )
}

pub(super) fn terminal_app() -> &'static str {
    if cfg!(target_os = "macos") {
        "/System/Applications/Utilities/Terminal.app"
    } else if cfg!(target_os = "windows") {
        "wt.exe"
    } else {
        "x-terminal-emulator"
    }
}

pub(super) fn file_name_of(path: &str) -> String {
    Path::new(path)
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| path.to_owned())
}

pub(super) fn footer_action(
    id: &str,
    label: &str,
    shortcut: impl Into<String>,
    icon_key: &str,
    action: ItemAction,
) -> NamedAction {
    NamedAction::new(id, label, shortcut, action).with_icon(icon_key)
}

pub(super) fn detected_vscode_app() -> Option<String> {
    static CACHE: OnceLock<Option<String>> = OnceLock::new();
    CACHE.get_or_init(locate_vscode_app).clone()
}

pub(super) fn locate_vscode_app() -> Option<String> {
    #[cfg(target_os = "macos")]
    {
        for candidate in macos_vscode_app_candidates() {
            if candidate.is_dir() {
                return Some(candidate.to_string_lossy().into_owned());
            }
        }
    }
    locate_code_cli()
}

#[cfg(target_os = "macos")]
pub(super) fn macos_vscode_app_candidates() -> Vec<PathBuf> {
    let mut paths = vec![PathBuf::from("/Applications/Visual Studio Code.app")];
    if let Some(home) = dirs::home_dir() {
        paths.push(home.join("Applications/Visual Studio Code.app"));
    }
    paths
}

pub(super) fn locate_code_cli() -> Option<String> {
    let path_var = std::env::var_os("PATH")?;
    for directory in std::env::split_paths(&path_var) {
        for name in code_cli_names() {
            let candidate = directory.join(name);
            if is_executable_file(&candidate) {
                return Some(candidate.to_string_lossy().into_owned());
            }
        }
    }
    None
}

pub(super) fn code_cli_names() -> &'static [&'static str] {
    if cfg!(windows) {
        &["code.cmd", "code.exe", "code"]
    } else {
        &["code"]
    }
}

pub(super) fn is_executable_file(path: &Path) -> bool {
    let Ok(meta) = std::fs::metadata(path) else {
        return false;
    };
    if !meta.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        true
    }
}
