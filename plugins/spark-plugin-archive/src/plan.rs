//! Query parsing and result rows. Passwords are masked before they reach the UI.

use std::path::{Component, Path, PathBuf};

use super::names::{
    archive_stem, assign_password, compress_title, extract_title, file_stem, is_intent_keyword,
    is_password_flag, looks_like_path, non_clobber, sanitize_stem, shared_parent, single_zip,
    strip_zip_suffix, subtitle_for, target_label, tokenize,
};

use serde::{Deserialize, Serialize};
use spark_plugin_guest::{
    ActionKind, ItemAction, ResultItem, action_complete, action_reveal, item_action,
};

pub const PASSWORD_MASK: &str = "••••••";
const PASSWORD_PROMPT: &str = "zip -p ";

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ArchiveArgs {
    pub output_name: Option<String>,
    pub password: Option<String>,
    pub password_pending: bool,
    pub paths: Vec<PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JobPayload {
    pub op: String,
    pub sources: Vec<String>,
    pub directory: String,
    pub stem: String,
    pub secret_id: Option<String>,
    pub encrypted: bool,
}

pub fn parse_archive_args(input: &str) -> ArchiveArgs {
    let mut args = ArchiveArgs::default();
    let tokens = tokenize(input);
    let mut index = 0;
    while index < tokens.len() {
        let token = tokens[index].clone();
        if is_password_flag(&token) {
            index += 1;
            if index >= tokens.len() {
                args.password = None;
                args.password_pending = true;
            } else {
                assign_password(&mut args, &tokens[index]);
                index += 1;
            }
            continue;
        }
        if let Some(value) = token.strip_prefix("--password=") {
            assign_password(&mut args, value);
            index += 1;
            continue;
        }
        if let Some(value) = token.strip_prefix("pass:") {
            assign_password(&mut args, value);
            index += 1;
            continue;
        }
        if is_intent_keyword(&token) || token.starts_with('-') {
            index += 1;
            continue;
        }
        if looks_like_path(&token) {
            args.paths.push(PathBuf::from(token));
            index += 1;
            continue;
        }
        if args.output_name.is_none()
            && let Some(stem) = sanitize_stem(&strip_zip_suffix(&token))
        {
            args.output_name = Some(stem);
        }
        index += 1;
    }
    args
}

pub fn contains_archive_keyword(query: &str) -> bool {
    tokenize(query).iter().any(|token| is_intent_keyword(token))
}

pub fn entry_is_safe(name: &str) -> bool {
    let trimmed = name.trim();
    if trimmed.is_empty() || trimmed.contains('\0') {
        return false;
    }
    if trimmed.starts_with('/') || trimmed.starts_with('\\') {
        return false;
    }
    let path = Path::new(trimmed);
    if path.is_absolute() {
        return false;
    }
    path.components()
        .all(|component| matches!(component, Component::Normal(_) | Component::CurDir))
}

pub fn redact(text: &str, secret: Option<&str>) -> String {
    match secret.map(str::trim).filter(|value| !value.is_empty()) {
        Some(secret) => text.replace(secret, PASSWORD_MASK),
        None => text.to_owned(),
    }
}

pub fn items_for(
    parsed: &ArchiveArgs,
    targets: &[PathBuf],
    secret_id: Option<String>,
    occupied: impl Fn(&Path) -> bool,
) -> Vec<ResultItem> {
    if parsed.password_pending {
        return vec![hint(
            "archive-compress:hint:password",
            "Enter a password",
            "Continue after -p. The password is masked and never shown.",
        )];
    }
    let Some(directory) = shared_parent(targets) else {
        return vec![hint(
            "archive-compress:hint:parent",
            "Cannot choose a destination folder",
            "The selected items do not share a parent directory",
        )];
    };
    let encrypted = parsed
        .password
        .as_deref()
        .is_some_and(|value| !value.is_empty());
    let label = target_label(targets);
    let stem = archive_stem(targets, parsed.output_name.as_deref());
    let archive_path = non_clobber(&directory, &stem, Some("zip"), &occupied);
    let mut items = Vec::new();
    if let Some(archive) = single_zip(targets) {
        let folder_stem = file_stem(archive);
        let folder = non_clobber(&directory, &folder_stem, None, &occupied);
        items.push(action_row(
            format!("archive-compress:extract:{}", folder.display()),
            extract_title(archive, &folder, encrypted),
            subtitle_for(&directory, encrypted),
            if encrypted { "Encrypted" } else { "Extract" },
            3_000,
            &folder,
            "extract",
            &JobPayload {
                op: "extract".into(),
                sources: vec![archive.display().to_string()],
                directory: directory.display().to_string(),
                stem: folder_stem,
                secret_id: secret_id.clone(),
                encrypted,
            },
        ));
    }
    items.push(action_row(
        format!("archive-compress:compress:{}", archive_path.display()),
        compress_title(&label, &archive_path, encrypted),
        subtitle_for(&directory, encrypted),
        if encrypted { "Encrypted" } else { "ZIP" },
        2_000,
        &archive_path,
        "compress",
        &JobPayload {
            op: "compress".into(),
            sources: targets
                .iter()
                .map(|path| path.display().to_string())
                .collect(),
            directory: directory.display().to_string(),
            stem,
            secret_id,
            encrypted,
        },
    ));
    if !encrypted {
        items.push(ResultItem {
            id: "archive-compress:password".into(),
            title: "Compress with Password…".into(),
            subtitle: "Type a password and press Enter. It is never shown.".into(),
            icon_key: "archive".into(),
            badge: Some("Password".into()),
            path: None,
            preview_text: None,
            autocomplete: Some(PASSWORD_PROMPT.into()),
            score: 1_000,
            primary_action: action_complete("password", PASSWORD_PROMPT),
            secondary_actions: Vec::new(),
            control: None,
        });
    }
    items.sort_by_key(|item| std::cmp::Reverse(item.score));
    items
}

pub fn hint(id: &str, title: &str, subtitle: &str) -> ResultItem {
    ResultItem {
        id: id.to_owned(),
        title: title.to_owned(),
        subtitle: subtitle.to_owned(),
        icon_key: "archive".into(),
        badge: None,
        path: None,
        preview_text: None,
        autocomplete: None,
        score: 1,
        primary_action: item_action("hint", "Hint", "", ActionKind::PluginExecute, ""),
        secondary_actions: Vec::new(),
        control: None,
    }
}

#[allow(clippy::too_many_arguments)]
fn action_row(
    id: String,
    title: String,
    subtitle: String,
    badge: &str,
    score: i64,
    path: &Path,
    action_id: &str,
    payload: &JobPayload,
) -> ResultItem {
    let path_text = path.display().to_string();
    let encoded = serde_json::to_string(payload).unwrap_or_default();
    ResultItem {
        id,
        title,
        subtitle,
        icon_key: "archive".into(),
        badge: Some(badge.to_owned()),
        path: Some(path_text.clone()),
        preview_text: None,
        autocomplete: None,
        score,
        primary_action: ItemAction {
            id: action_id.to_owned(),
            label: if action_id == "extract" {
                "Extract".into()
            } else {
                "Compress".into()
            },
            shortcut_hint: "↩".into(),
            icon_key: Some("archive".into()),
            kind: ActionKind::PluginExecute,
            target: encoded,
            app_name: None,
        },
        secondary_actions: vec![action_reveal("reveal", path_text)],
        control: None,
    }
}
