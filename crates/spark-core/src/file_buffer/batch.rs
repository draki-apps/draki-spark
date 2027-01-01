#![allow(unused_imports)]
#[allow(unused_imports)]
use std::collections::HashSet;

use std::env;

use std::ffi::OsString;

use std::fs::{self, File, OpenOptions};

use std::io::{self, ErrorKind};

use std::path::{Component, Path, PathBuf};

use std::process::{Command, Output, Stdio};

use std::sync::Mutex;

use std::sync::atomic::{AtomicU64, Ordering};

use std::time::{SystemTime, UNIX_EPOCH};

#[cfg(target_os = "macos")]
use std::ffi::{CString, c_char};

use anyhow::{Context, Result, bail};

use serde::{Deserialize, Serialize};

use crate::files::shorten_home_path;

use crate::model::{ItemAction, ItemKind, SearchItem};

#[allow(unused_imports)]
use super::*;

impl BatchAction {
    /// Stable id stored on [`ItemAction::ExecutePlugin`].
    #[must_use]
    pub fn action_id(&self) -> &'static str {
        match self {
            Self::CopyAbsolutePaths => "copy_absolute_paths",
            Self::CopyShortPaths => "copy_short_paths",
            Self::OpenAll => "open_all",
            Self::OpenAllInApp { .. } => "open_all_in_app",
            Self::RevealAllInFinder => "reveal_all_in_finder",
            Self::ArchiveZip { .. } => "archive_zip",
            Self::CopyToDir { .. } => "copy_to_dir",
            Self::MoveToDir { .. } => "move_to_dir",
            Self::ClearBuffer => "clear_buffer",
        }
    }

    /// JSON payload stored beside [`Self::action_id`].
    #[must_use]
    pub fn to_payload(&self) -> String {
        serde_json::to_string(self).unwrap_or_else(|_| "{}".to_string())
    }
}

/// Rebuilds a [`BatchAction`] from a plugin `action_id` and JSON payload.
///
/// A non-empty payload must be a serialized action and, when `action_id` is set, must agree
/// with it. An empty payload selects a parameter-less action by id.
pub fn parse_batch_action(action_id: &str, payload: &str) -> Result<BatchAction> {
    let payload = payload.trim();
    if !payload.is_empty() {
        let action = serde_json::from_str::<BatchAction>(payload)
            .context("invalid file buffer action payload")?;
        if !action_id.is_empty() && action.action_id() != action_id {
            bail!(
                "file buffer payload {} does not match action id {action_id}",
                action.action_id()
            );
        }
        return Ok(action);
    }
    match action_id {
        "copy_absolute_paths" => Ok(BatchAction::CopyAbsolutePaths),
        "copy_short_paths" => Ok(BatchAction::CopyShortPaths),
        "open_all" => Ok(BatchAction::OpenAll),
        "reveal_all_in_finder" => Ok(BatchAction::RevealAllInFinder),
        "clear_buffer" => Ok(BatchAction::ClearBuffer),
        "open_all_in_app" | "archive_zip" | "copy_to_dir" | "move_to_dir" => {
            bail!("file buffer action {action_id} requires a JSON payload")
        }
        "" => bail!("file buffer action id is empty"),
        other => bail!("unknown file buffer action {other}"),
    }
}

/// Runs `action` against `paths` without a shell and without overwriting existing files.
///
/// Copy and move skip destinations that already exist. Archives reserve a free name such as
/// `Spark Archive.zip` or `Spark Archive (2).zip`. [`BatchAction::ClearBuffer`] only sets
/// [`BatchOutcome::should_clear_buffer`].
pub fn execute_batch_action(paths: &[PathBuf], action: BatchAction) -> Result<BatchOutcome> {
    match action {
        BatchAction::CopyAbsolutePaths => Ok(copy_outcome(paths, false)),
        BatchAction::CopyShortPaths => Ok(copy_outcome(paths, true)),
        BatchAction::OpenAll => {
            ensure_nonempty(paths)?;
            run_open(&open_all_args(paths))?;
            Ok(toast_outcome(format!(
                "Opened {}",
                counted(paths.len(), "file", "files")
            )))
        }
        BatchAction::OpenAllInApp { app } => {
            ensure_nonempty(paths)?;
            let app = app.trim();
            if app.is_empty() {
                bail!("application name is empty");
            }
            run_open(&open_in_app_args(app, paths))?;
            Ok(toast_outcome(format!(
                "Opened {} in {app}",
                counted(paths.len(), "file", "files")
            )))
        }
        BatchAction::RevealAllInFinder => {
            ensure_nonempty(paths)?;
            run_open(&reveal_args(paths))?;
            Ok(toast_outcome(format!(
                "Revealed {} in Finder",
                counted(paths.len(), "file", "files")
            )))
        }
        BatchAction::ArchiveZip {
            destination_dir,
            archive_name,
        } => {
            let created = archive_paths(paths, &destination_dir, archive_name.as_deref())?;
            let name = display_name(&created);
            Ok(BatchOutcome {
                toast: Some(format!(
                    "Compressed {} into {name}",
                    counted(paths.len(), "file", "files")
                )),
                created_path: Some(created),
                ..BatchOutcome::default()
            })
        }
        BatchAction::CopyToDir { destination_dir } => {
            ensure_nonempty(paths)?;
            let report = transfer_paths(paths, &destination_dir, TransferOp::Copy)?;
            Ok(toast_outcome(report.toast(TransferOp::Copy)))
        }
        BatchAction::MoveToDir { destination_dir } => {
            ensure_nonempty(paths)?;
            let report = transfer_paths(paths, &destination_dir, TransferOp::Move)?;
            Ok(toast_outcome(report.toast(TransferOp::Move)))
        }
        BatchAction::ClearBuffer => Ok(BatchOutcome {
            toast: Some(if paths.is_empty() {
                "File buffer is already empty".to_string()
            } else {
                format!("Cleared {}", counted(paths.len(), "file", "files"))
            }),
            should_clear_buffer: true,
            ..BatchOutcome::default()
        }),
    }
}

#[derive(Clone, Copy, Debug)]
pub(super) enum TransferOp {
    Copy,
    Move,
}

impl TransferOp {
    pub(super) fn past(self) -> &'static str {
        match self {
            Self::Copy => "Copied",
            Self::Move => "Moved",
        }
    }

    pub(super) fn verb(self) -> &'static str {
        match self {
            Self::Copy => "copy",
            Self::Move => "move",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum TransferEffect {
    Done,
    Skipped,
}

#[derive(Debug, Default)]
pub(super) struct TransferReport {
    pub(super) done: usize,
    pub(super) skipped: usize,
    pub(super) failures: Vec<String>,
}

impl TransferReport {
    pub(super) fn toast(&self, op: TransferOp) -> String {
        let mut message = format!("{} {}", op.past(), counted(self.done, "file", "files"));
        if self.skipped > 0 {
            message.push_str(&format!(", skipped {} existing", self.skipped));
        }
        message
    }
}

pub(super) struct ItemDraft {
    pub(super) action: BatchAction,
    pub(super) title: String,
    pub(super) icon_key: &'static str,
    pub(super) path: Option<PathBuf>,
}

pub(super) fn draft(
    action: BatchAction,
    title: String,
    icon_key: &'static str,
    path: Option<PathBuf>,
) -> ItemDraft {
    ItemDraft {
        action,
        title,
        icon_key,
        path,
    }
}

pub(super) fn batch_item(index: usize, item: ItemDraft, subtitle: &str) -> SearchItem {
    let action_id = item.action.action_id().to_string();
    let payload = item.action.to_payload();
    let rank = i64::try_from(index).unwrap_or(i64::MAX);
    SearchItem {
        id: format!("{FILE_BUFFER_PLUGIN_ID}:{action_id}"),
        title: item.title,
        subtitle: subtitle.to_string(),
        kind: ItemKind::Plugin,
        icon_key: item.icon_key.to_string(),
        path: item.path.map(|path| path.to_string_lossy().into_owned()),
        preview_text: None,
        badge: None,
        autocomplete: None,
        score: 10_000 - rank * 10,
        primary_action: ItemAction::ExecutePlugin {
            plugin_id: FILE_BUFFER_PLUGIN_ID.to_string(),
            action_id,
            payload,
        },
        secondary_actions: Vec::new(),

        control: None,
    }
}

pub(super) fn copy_outcome(paths: &[PathBuf], short: bool) -> BatchOutcome {
    let lines = paths
        .iter()
        .map(|path| {
            if short {
                short_path(path)
            } else {
                path.to_string_lossy().into_owned()
            }
        })
        .collect::<Vec<_>>();
    let noun = if short {
        ("short path", "short paths")
    } else {
        ("absolute path", "absolute paths")
    };
    BatchOutcome {
        toast: Some(format!("Copied {}", counted(lines.len(), noun.0, noun.1))),
        copy_text: Some(lines.join("\n")),
        ..BatchOutcome::default()
    }
}

pub(super) fn toast_outcome(toast: impl Into<String>) -> BatchOutcome {
    BatchOutcome {
        toast: Some(toast.into()),
        ..BatchOutcome::default()
    }
}

pub(super) fn ensure_nonempty(paths: &[PathBuf]) -> Result<()> {
    if paths.is_empty() {
        bail!("file buffer is empty");
    }
    Ok(())
}

pub(super) fn short_path(path: &Path) -> String {
    shorten_home_path(&path.to_string_lossy())
}

pub(super) fn counted(count: usize, singular: &str, plural: &str) -> String {
    format!("{count} {}", plural_word(count, singular, plural))
}

pub(super) fn plural_word<'a>(count: usize, singular: &'a str, plural: &'a str) -> &'a str {
    if count == 1 { singular } else { plural }
}

pub(super) fn file_summary(paths: &[PathBuf]) -> String {
    const SHOWN: usize = 3;
    let shown = paths
        .iter()
        .take(SHOWN)
        .map(|path| display_name(path))
        .collect::<Vec<_>>();
    if paths.len() <= SHOWN {
        shown.join(", ")
    } else {
        format!("{}, and {} more", shown.join(", "), paths.len() - SHOWN)
    }
}

pub(super) fn display_name(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| "item".to_string())
}

pub(super) fn dir_label(dir: &Path) -> String {
    dir.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| dir.to_string_lossy().into_owned())
}

pub(super) fn default_archive_dir(paths: &[PathBuf]) -> PathBuf {
    if let Some(parent) = paths.first().and_then(|path| path.parent())
        && !parent.as_os_str().is_empty()
    {
        return parent.to_path_buf();
    }
    dirs::home_dir().unwrap_or_else(env::temp_dir)
}

pub(super) fn open_all_args(paths: &[PathBuf]) -> Vec<OsString> {
    let mut args = vec![OsString::from("--")];
    args.extend(paths.iter().map(|path| path.as_os_str().to_os_string()));
    args
}

pub(super) fn open_in_app_args(app: &str, paths: &[PathBuf]) -> Vec<OsString> {
    let mut args = vec![
        OsString::from("-a"),
        OsString::from(app),
        OsString::from("--"),
    ];
    args.extend(paths.iter().map(|path| path.as_os_str().to_os_string()));
    args
}

pub(super) fn reveal_args(paths: &[PathBuf]) -> Vec<OsString> {
    let mut args = vec![OsString::from("-R"), OsString::from("--")];
    args.extend(paths.iter().map(|path| path.as_os_str().to_os_string()));
    args
}

pub(super) fn run_open(args: &[OsString]) -> Result<()> {
    if !cfg!(target_os = "macos") {
        bail!("opening files with {OPEN_BIN} is only supported on macOS");
    }
    let output = Command::new(OPEN_BIN)
        .args(args)
        .stdin(Stdio::null())
        .output()
        .with_context(|| format!("failed to run {OPEN_BIN}"))?;
    ensure_success("open", &output)
}

pub(super) fn ensure_success(program: &str, output: &Output) -> Result<()> {
    if output.status.success() {
        return Ok(());
    }
    let stderr = String::from_utf8_lossy(&output.stderr);
    let stdout = String::from_utf8_lossy(&output.stdout);
    let detail = if !stderr.trim().is_empty() {
        stderr.trim()
    } else {
        stdout.trim()
    };
    if detail.is_empty() {
        bail!("{program} exited with {}", output.status);
    }
    bail!("{program} exited with {}: {detail}", output.status);
}
