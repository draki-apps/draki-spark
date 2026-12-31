//! Alfred-style file buffer: an ordered, de-duplicated path queue and safe batch actions.
//!
//! Paths are normalized (tilde expansion, absolute form, collapsed `.` / `..`) and de-duplicated
//! without losing insertion order. Batch actions never go through a shell and never silently
//! overwrite an existing file.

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

/// Maximum number of paths kept in a [`FileBuffer`].
pub const MAX_BUFFERED_FILES: usize = 64;

/// Plugin id used by batch rows so a `PluginHub` can dispatch them later.
pub const FILE_BUFFER_PLUGIN_ID: &str = "file-buffer";

const VS_CODE_APP_NAME: &str = "Visual Studio Code";
const DEFAULT_ARCHIVE_NAME: &str = "Spark Archive.zip";
const OPEN_BIN: &str = "/usr/bin/open";
const DITTO_BIN: &str = "/usr/bin/ditto";
const ZIP_BIN: &str = "/usr/bin/zip";

#[cfg(target_os = "macos")]
const RENAME_EXCL: u32 = 0x0000_0004;

#[cfg(target_os = "macos")]
unsafe extern "C" {
    fn renamex_np(from: *const c_char, to: *const c_char, flags: u32) -> i32;
}

/// Thread-safe, capped queue of normalized file and directory paths.
#[derive(Debug)]
pub struct FileBuffer {
    entries: Mutex<Vec<PathBuf>>,
}

/// Result of [`FileBuffer::add`]. The count is the length after the call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BufferChange {
    /// The path was inserted.
    Added(usize),
    /// The normalized path was already present, or the input was empty.
    AlreadyPresent(usize),
    /// The queue is at [`MAX_BUFFERED_FILES`] and the path was not inserted.
    Full(usize),
}

/// Result of [`FileBuffer::toggle`]. The count is the length after the call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BufferToggle {
    /// The path was not present and is now inserted.
    Added(usize),
    /// The path was present and has been removed.
    Removed(usize),
    /// The path was absent, but the queue is full. An empty path is also rejected.
    Full(usize),
}

/// Batch operation dispatched by `action_id` plus a JSON [`BatchAction`] payload.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum BatchAction {
    CopyAbsolutePaths,
    CopyShortPaths,
    OpenAll,
    OpenAllInApp {
        app: String,
    },
    RevealAllInFinder,
    ArchiveZip {
        destination_dir: PathBuf,
        archive_name: Option<String>,
    },
    CopyToDir {
        destination_dir: PathBuf,
    },
    MoveToDir {
        destination_dir: PathBuf,
    },
    ClearBuffer,
}

/// What the host should do after a batch action runs.
///
/// [`Self::should_clear_buffer`] does not mutate the queue; the caller clears it.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct BatchOutcome {
    pub toast: Option<String>,
    pub copy_text: Option<String>,
    pub created_path: Option<PathBuf>,
    pub should_clear_buffer: bool,
}

impl FileBuffer {
    /// Creates an empty buffer.
    #[must_use]
    pub fn new() -> Self {
        Self {
            entries: Mutex::new(Vec::new()),
        }
    }

    /// Inserts `path` when its normalized form is new and the queue has room.
    #[must_use]
    pub fn add(&self, path: PathBuf) -> BufferChange {
        let Some(normalized) = lexical_absolute(&path) else {
            return BufferChange::AlreadyPresent(self.len());
        };
        let mut entries = self.lock();
        if entries
            .iter()
            .any(|existing| paths_equivalent(existing, &normalized))
        {
            return BufferChange::AlreadyPresent(entries.len());
        }
        if entries.len() >= MAX_BUFFERED_FILES {
            return BufferChange::Full(entries.len());
        }
        entries.push(normalized);
        BufferChange::Added(entries.len())
    }

    /// Removes the normalized path. Returns whether anything was removed.
    pub fn remove(&self, path: &Path) -> bool {
        let Some(normalized) = lexical_absolute(path) else {
            return false;
        };
        let mut entries = self.lock();
        let before = entries.len();
        entries.retain(|existing| !paths_equivalent(existing, &normalized));
        entries.len() != before
    }

    /// Removes `path` when it is queued; otherwise inserts it.
    #[must_use]
    pub fn toggle(&self, path: PathBuf) -> BufferToggle {
        let Some(normalized) = lexical_absolute(&path) else {
            return BufferToggle::Full(self.len());
        };
        let mut entries = self.lock();
        if let Some(index) = entries
            .iter()
            .position(|existing| paths_equivalent(existing, &normalized))
        {
            entries.remove(index);
            return BufferToggle::Removed(entries.len());
        }
        if entries.len() >= MAX_BUFFERED_FILES {
            return BufferToggle::Full(entries.len());
        }
        entries.push(normalized);
        BufferToggle::Added(entries.len())
    }

    /// Drops every path and returns how many were removed.
    pub fn clear(&self) -> usize {
        let mut entries = self.lock();
        let removed = entries.len();
        entries.clear();
        removed
    }

    /// Returns whether the normalized path is queued.
    #[must_use]
    pub fn contains(&self, path: &Path) -> bool {
        let Some(normalized) = lexical_absolute(path) else {
            return false;
        };
        self.lock()
            .iter()
            .any(|existing| paths_equivalent(existing, &normalized))
    }

    /// Returns the number of queued paths.
    #[must_use]
    pub fn len(&self) -> usize {
        self.lock().len()
    }

    /// Returns whether the queue has no paths.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.lock().is_empty()
    }

    /// Returns queued paths in insertion order.
    #[must_use]
    pub fn paths(&self) -> Vec<PathBuf> {
        self.lock().clone()
    }

    /// Drops paths that no longer resolve, including broken symlinks.
    ///
    /// Returns how many entries were removed.
    pub fn prune_missing(&self) -> usize {
        let mut entries = self.lock();
        let before = entries.len();
        entries.retain(|path| path.exists());
        before - entries.len()
    }

    /// Builds launcher rows for every batch action that applies to the current queue.
    ///
    /// `target_dir` enables copy/move rows and is also the zip destination. Without it, zip
    /// archives land next to the first buffered path. VS Code is offered only when
    /// `vscode_available` is set; the row still opens the app by its real macOS name.
    #[must_use]
    pub fn batch_items(
        &self,
        target_dir: Option<&Path>,
        vscode_available: bool,
    ) -> Vec<SearchItem> {
        let paths = self.paths();
        if paths.is_empty() {
            return Vec::new();
        }
        let count = paths.len();
        let subtitle = file_summary(&paths);
        let archive_dir = target_dir
            .map(Path::to_path_buf)
            .unwrap_or_else(|| default_archive_dir(&paths));
        let mut drafts = vec![
            draft(
                BatchAction::CopyAbsolutePaths,
                format!("Copy {}", counted(count, "Path", "Paths")),
                "copy",
                None,
            ),
            draft(
                BatchAction::CopyShortPaths,
                format!("Copy {}", counted(count, "Short Path", "Short Paths")),
                "copy",
                None,
            ),
            draft(
                BatchAction::OpenAll,
                format!("Open {}", counted(count, "File", "Files")),
                "folder",
                None,
            ),
        ];
        if vscode_available {
            drafts.push(draft(
                BatchAction::OpenAllInApp {
                    app: VS_CODE_APP_NAME.to_string(),
                },
                format!("Open {} in VS Code", counted(count, "File", "Files")),
                "app",
                None,
            ));
        }
        drafts.push(draft(
            BatchAction::RevealAllInFinder,
            format!("Reveal {} in Finder", counted(count, "File", "Files")),
            "finder",
            None,
        ));
        drafts.push(draft(
            BatchAction::ArchiveZip {
                destination_dir: archive_dir.clone(),
                archive_name: None,
            },
            format!("Compress {} to Zip", counted(count, "File", "Files")),
            "archive",
            Some(archive_dir),
        ));
        if let Some(target_dir) = target_dir {
            let label = dir_label(target_dir);
            let destination = target_dir.to_path_buf();
            drafts.push(draft(
                BatchAction::CopyToDir {
                    destination_dir: destination.clone(),
                },
                format!("Copy {} to {label}", counted(count, "File", "Files")),
                "copy",
                Some(destination.clone()),
            ));
            drafts.push(draft(
                BatchAction::MoveToDir {
                    destination_dir: destination.clone(),
                },
                format!("Move {} to {label}", counted(count, "File", "Files")),
                "folder",
                Some(destination),
            ));
        }
        drafts.push(draft(
            BatchAction::ClearBuffer,
            format!("Clear Buffer ({})", counted(count, "file", "files")),
            "trash",
            None,
        ));
        drafts
            .into_iter()
            .enumerate()
            .map(|(index, item)| batch_item(index, item, &subtitle))
            .collect()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Vec<PathBuf>> {
        self.entries.lock().unwrap_or_else(|err| err.into_inner())
    }
}

impl Default for FileBuffer {
    fn default() -> Self {
        Self::new()
    }
}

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
enum TransferOp {
    Copy,
    Move,
}

impl TransferOp {
    fn past(self) -> &'static str {
        match self {
            Self::Copy => "Copied",
            Self::Move => "Moved",
        }
    }

    fn verb(self) -> &'static str {
        match self {
            Self::Copy => "copy",
            Self::Move => "move",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TransferEffect {
    Done,
    Skipped,
}

#[derive(Debug, Default)]
struct TransferReport {
    done: usize,
    skipped: usize,
    failures: Vec<String>,
}

impl TransferReport {
    fn toast(&self, op: TransferOp) -> String {
        let mut message = format!("{} {}", op.past(), counted(self.done, "file", "files"));
        if self.skipped > 0 {
            message.push_str(&format!(", skipped {} existing", self.skipped));
        }
        message
    }
}

struct ItemDraft {
    action: BatchAction,
    title: String,
    icon_key: &'static str,
    path: Option<PathBuf>,
}

fn draft(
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

fn batch_item(index: usize, item: ItemDraft, subtitle: &str) -> SearchItem {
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

fn copy_outcome(paths: &[PathBuf], short: bool) -> BatchOutcome {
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

fn toast_outcome(toast: impl Into<String>) -> BatchOutcome {
    BatchOutcome {
        toast: Some(toast.into()),
        ..BatchOutcome::default()
    }
}

fn ensure_nonempty(paths: &[PathBuf]) -> Result<()> {
    if paths.is_empty() {
        bail!("file buffer is empty");
    }
    Ok(())
}

fn short_path(path: &Path) -> String {
    shorten_home_path(&path.to_string_lossy())
}

fn counted(count: usize, singular: &str, plural: &str) -> String {
    format!("{count} {}", plural_word(count, singular, plural))
}

fn plural_word<'a>(count: usize, singular: &'a str, plural: &'a str) -> &'a str {
    if count == 1 { singular } else { plural }
}

fn file_summary(paths: &[PathBuf]) -> String {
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

fn display_name(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| "item".to_string())
}

fn dir_label(dir: &Path) -> String {
    dir.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| dir.to_string_lossy().into_owned())
}

fn default_archive_dir(paths: &[PathBuf]) -> PathBuf {
    if let Some(parent) = paths.first().and_then(|path| path.parent())
        && !parent.as_os_str().is_empty()
    {
        return parent.to_path_buf();
    }
    dirs::home_dir().unwrap_or_else(env::temp_dir)
}

fn open_all_args(paths: &[PathBuf]) -> Vec<OsString> {
    let mut args = vec![OsString::from("--")];
    args.extend(paths.iter().map(|path| path.as_os_str().to_os_string()));
    args
}

fn open_in_app_args(app: &str, paths: &[PathBuf]) -> Vec<OsString> {
    let mut args = vec![
        OsString::from("-a"),
        OsString::from(app),
        OsString::from("--"),
    ];
    args.extend(paths.iter().map(|path| path.as_os_str().to_os_string()));
    args
}

fn reveal_args(paths: &[PathBuf]) -> Vec<OsString> {
    let mut args = vec![OsString::from("-R"), OsString::from("--")];
    args.extend(paths.iter().map(|path| path.as_os_str().to_os_string()));
    args
}

fn run_open(args: &[OsString]) -> Result<()> {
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

fn ensure_success(program: &str, output: &Output) -> Result<()> {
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

fn archive_paths(
    paths: &[PathBuf],
    destination_dir: &Path,
    archive_name: Option<&str>,
) -> Result<PathBuf> {
    ensure_nonempty(paths)?;
    let missing = paths
        .iter()
        .filter(|path| !path_occupied(path))
        .map(|path| path.display().to_string())
        .collect::<Vec<_>>();
    if !missing.is_empty() {
        bail!("cannot archive missing paths: {}", missing.join(", "));
    }
    let staging = TempDirGuard::create("spark-archive")?;
    stage_sources(paths, staging.path())?;
    let destination = reserve_archive_path(destination_dir, archive_name)?;
    if let Err(err) = write_archive(staging.path(), &destination) {
        let _ = fs::remove_file(&destination);
        return Err(err);
    }
    Ok(destination)
}

fn stage_sources(paths: &[PathBuf], staging: &Path) -> Result<()> {
    let mut used = HashSet::new();
    for path in paths {
        let name = unique_entry_name(&display_name(path), &mut used);
        stage_one(path, &staging.join(name))?;
    }
    Ok(())
}

fn stage_one(src: &Path, dest: &Path) -> Result<()> {
    if Path::new(DITTO_BIN).is_file() {
        let output = Command::new(DITTO_BIN)
            .arg(src)
            .arg(dest)
            .stdin(Stdio::null())
            .output()
            .with_context(|| format!("failed to run {DITTO_BIN}"))?;
        return ensure_success("ditto", &output);
    }
    copy_exclusive(src, dest).with_context(|| format!("failed to stage {}", src.display()))
}

fn write_archive(staging: &Path, destination: &Path) -> Result<()> {
    if Path::new(DITTO_BIN).is_file() {
        let output = Command::new(DITTO_BIN)
            .arg("-c")
            .arg("-k")
            .arg("--sequesterRsrc")
            .arg(staging)
            .arg(destination)
            .stdin(Stdio::null())
            .output()
            .with_context(|| format!("failed to run {DITTO_BIN}"))?;
        return ensure_success("ditto", &output);
    }
    if Path::new(ZIP_BIN).is_file() {
        return run_zip(staging, destination);
    }
    bail!("neither {DITTO_BIN} nor {ZIP_BIN} is available");
}

fn run_zip(staging: &Path, destination: &Path) -> Result<()> {
    if path_occupied(destination) {
        fs::remove_file(destination).with_context(|| {
            format!(
                "failed to replace reserved archive {}",
                destination.display()
            )
        })?;
    }
    let names = staging_names(staging)?;
    let output = Command::new(ZIP_BIN)
        .current_dir(staging)
        .arg("-r")
        .arg("-X")
        .arg("-y")
        .arg("-q")
        .arg(destination)
        .args(&names)
        .stdin(Stdio::null())
        .output()
        .with_context(|| format!("failed to run {ZIP_BIN}"))?;
    ensure_success("zip", &output)
}

fn staging_names(staging: &Path) -> Result<Vec<OsString>> {
    let mut names = Vec::new();
    for entry in fs::read_dir(staging).context("failed to read archive staging directory")? {
        let entry = entry.context("failed to read archive staging entry")?;
        names.push(entry.file_name());
    }
    if names.is_empty() {
        bail!("nothing to archive");
    }
    Ok(names)
}

fn reserve_archive_path(dir: &Path, requested: Option<&str>) -> Result<PathBuf> {
    prepare_directory(dir)?;
    let sanitized = sanitize_archive_name(requested);
    let stem = zip_stem(&sanitized);
    for number in 1..100_000 {
        let name = if number == 1 {
            sanitized.clone()
        } else {
            format!("{stem} ({number}).zip")
        };
        let candidate = dir.join(&name);
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&candidate)
        {
            Ok(file) => {
                drop(file);
                return Ok(candidate);
            }
            Err(err) if err.kind() == ErrorKind::AlreadyExists || candidate.is_dir() => {}
            Err(err) => {
                return Err(err)
                    .with_context(|| format!("failed to reserve {}", candidate.display()));
            }
        }
    }
    bail!(
        "could not allocate a unique archive name in {}",
        dir.display()
    )
}

fn sanitize_archive_name(requested: Option<&str>) -> String {
    let Some(raw) = requested.map(str::trim).filter(|value| !value.is_empty()) else {
        return DEFAULT_ARCHIVE_NAME.to_string();
    };
    let Some(file_name) = Path::new(raw)
        .file_name()
        .and_then(|name| name.to_str())
        .map(str::trim)
        .filter(|name| !name.is_empty() && *name != "." && *name != "..")
    else {
        return DEFAULT_ARCHIVE_NAME.to_string();
    };
    if file_name.to_ascii_lowercase().ends_with(".zip") {
        file_name.to_string()
    } else {
        format!("{file_name}.zip")
    }
}

fn zip_stem(file_name: &str) -> String {
    Path::new(file_name)
        .file_stem()
        .and_then(|stem| stem.to_str())
        .filter(|stem| !stem.is_empty())
        .unwrap_or("Spark Archive")
        .to_string()
}

fn unique_entry_name(base: &str, used: &mut HashSet<String>) -> String {
    if used.insert(base.to_string()) {
        return base.to_string();
    }
    for number in 2..100_000 {
        let candidate = disambiguate_name(base, number);
        if used.insert(candidate.clone()) {
            return candidate;
        }
    }
    let fallback = format!("{base}-{}", used.len() + 1);
    used.insert(fallback.clone());
    fallback
}

fn disambiguate_name(base: &str, number: usize) -> String {
    let path = Path::new(base);
    match (
        path.file_stem().and_then(|stem| stem.to_str()),
        path.extension().and_then(|ext| ext.to_str()),
    ) {
        (Some(stem), Some(ext)) if !stem.is_empty() && !base.starts_with('.') => {
            format!("{stem} ({number}).{ext}")
        }
        _ => format!("{base} ({number})"),
    }
}

struct TempDirGuard(PathBuf);

impl TempDirGuard {
    fn create(prefix: &str) -> Result<Self> {
        Ok(Self(unique_temp_dir(prefix)?))
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn unique_temp_dir(prefix: &str) -> Result<PathBuf> {
    static COUNTER: AtomicU64 = AtomicU64::new(1);
    for _ in 0..32 {
        let nonce = COUNTER.fetch_add(1, Ordering::Relaxed);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or(0);
        let path = env::temp_dir().join(format!("{prefix}-{}-{nanos}-{nonce}", std::process::id()));
        match fs::create_dir(&path) {
            Ok(()) => return Ok(path),
            Err(err) if err.kind() == ErrorKind::AlreadyExists => {}
            Err(err) => {
                return Err(err).context("failed to create an archive staging directory");
            }
        }
    }
    bail!("could not create an archive staging directory")
}

fn transfer_paths(
    paths: &[PathBuf],
    destination_dir: &Path,
    op: TransferOp,
) -> Result<TransferReport> {
    prepare_directory(destination_dir)?;
    let mut report = TransferReport::default();
    for src in paths {
        if !path_occupied(src) {
            report.failures.push(format!("missing {}", src.display()));
            continue;
        }
        let Some(name) = src.file_name().filter(|name| !name.is_empty()) else {
            report
                .failures
                .push(format!("cannot {} {}", op.verb(), src.display()));
            continue;
        };
        if refuses_self_transfer(src, destination_dir) {
            report.failures.push(format!(
                "cannot {} a directory into itself: {}",
                op.verb(),
                src.display()
            ));
            continue;
        }
        let dest = destination_dir.join(name);
        if paths_equivalent(src, &dest) {
            report.skipped += 1;
            continue;
        }
        match transfer_one(op, src, &dest) {
            Ok(TransferEffect::Done) => report.done += 1,
            Ok(TransferEffect::Skipped) => report.skipped += 1,
            Err(err) => report.failures.push(err.to_string()),
        }
    }
    if !report.failures.is_empty() {
        bail!("{}; {}", report.toast(op), report.failures.join("; "));
    }
    Ok(report)
}

fn transfer_one(op: TransferOp, src: &Path, dest: &Path) -> Result<TransferEffect> {
    match op {
        TransferOp::Copy => copy_one(src, dest),
        TransferOp::Move => move_one(src, dest),
    }
}

fn copy_one(src: &Path, dest: &Path) -> Result<TransferEffect> {
    if path_occupied(dest) {
        return Ok(TransferEffect::Skipped);
    }
    match copy_exclusive(src, dest) {
        Ok(()) => Ok(TransferEffect::Done),
        Err(err) if err.kind() == ErrorKind::AlreadyExists => Ok(TransferEffect::Skipped),
        Err(err) => {
            let _ = remove_path(dest);
            Err(err)
                .with_context(|| format!("failed to copy {} to {}", src.display(), dest.display()))
        }
    }
}

fn move_one(src: &Path, dest: &Path) -> Result<TransferEffect> {
    move_one_inner(src, dest, false)
}

fn move_one_inner(src: &Path, dest: &Path, force_copy: bool) -> Result<TransferEffect> {
    if path_occupied(dest) {
        return Ok(TransferEffect::Skipped);
    }
    if !force_copy {
        match rename_exclusive(src, dest) {
            Ok(()) => return Ok(TransferEffect::Done),
            Err(err) if is_cross_device(&err) => {}
            Err(err) if err.kind() == ErrorKind::AlreadyExists => {
                return Ok(TransferEffect::Skipped);
            }
            Err(err) => {
                return Err(err).with_context(|| {
                    format!("failed to move {} to {}", src.display(), dest.display())
                });
            }
        }
    }
    move_by_copy(src, dest)
        .with_context(|| format!("failed to move {} to {}", src.display(), dest.display()))?;
    Ok(TransferEffect::Done)
}

fn move_by_copy(src: &Path, dest: &Path) -> io::Result<()> {
    if let Err(err) = copy_exclusive(src, dest) {
        if err.kind() != ErrorKind::AlreadyExists {
            let _ = remove_path(dest);
        }
        return Err(err);
    }
    if let Err(err) = remove_path(src) {
        let _ = remove_path(dest);
        return Err(err);
    }
    Ok(())
}

fn copy_exclusive(src: &Path, dest: &Path) -> io::Result<()> {
    let metadata = fs::symlink_metadata(src)?;
    let file_type = metadata.file_type();
    if file_type.is_symlink() {
        let target = fs::read_link(src)?;
        return symlink_exclusive(&target, dest);
    }
    if file_type.is_dir() {
        fs::create_dir(dest)?;
        for entry in fs::read_dir(src)? {
            let entry = entry?;
            copy_exclusive(&entry.path(), &dest.join(entry.file_name()))?;
        }
        return Ok(());
    }
    if !file_type.is_file() {
        return Err(io::Error::new(
            ErrorKind::InvalidInput,
            format!("unsupported file type at {}", src.display()),
        ));
    }
    let mut input = File::open(src)?;
    let mut output = OpenOptions::new().write(true).create_new(true).open(dest)?;
    io::copy(&mut input, &mut output)?;
    let _ = output.set_permissions(metadata.permissions());
    Ok(())
}

fn symlink_exclusive(target: &Path, dest: &Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(target, dest)
    }
    #[cfg(not(unix))]
    {
        let _ = (target, dest);
        Err(io::Error::new(
            ErrorKind::Unsupported,
            "symlink copy requires unix",
        ))
    }
}

/// Renames `src` onto `dest` only when `dest` does not already exist.
///
/// macOS uses `renamex_np(RENAME_EXCL)`. Other platforms reject an existing destination
/// before calling `rename`; that check is not atomic.
fn rename_exclusive(src: &Path, dest: &Path) -> io::Result<()> {
    #[cfg(target_os = "macos")]
    {
        rename_exclusive_macos(src, dest)
    }
    #[cfg(not(target_os = "macos"))]
    {
        if path_occupied(dest) {
            return Err(io::Error::new(
                ErrorKind::AlreadyExists,
                "destination exists",
            ));
        }
        fs::rename(src, dest)
    }
}

#[cfg(target_os = "macos")]
fn rename_exclusive_macos(src: &Path, dest: &Path) -> io::Result<()> {
    let from = c_path(src)?;
    let to = c_path(dest)?;
    // SAFETY: both pointers come from `CString`s that outlive this call.
    let rc = unsafe { renamex_np(from.as_ptr(), to.as_ptr(), RENAME_EXCL) };
    if rc == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

#[cfg(target_os = "macos")]
fn c_path(path: &Path) -> io::Result<CString> {
    use std::os::unix::ffi::OsStrExt;
    CString::new(path.as_os_str().as_bytes()).map_err(|_| {
        io::Error::new(
            ErrorKind::InvalidInput,
            "path contains an interior NUL byte",
        )
    })
}

fn remove_path(path: &Path) -> io::Result<()> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(err) if err.kind() == ErrorKind::NotFound => return Ok(()),
        Err(err) => return Err(err),
    };
    if metadata.is_dir() {
        fs::remove_dir_all(path)
    } else {
        fs::remove_file(path)
    }
}

fn refuses_self_transfer(src: &Path, destination_dir: &Path) -> bool {
    let Ok(metadata) = fs::symlink_metadata(src) else {
        return false;
    };
    if !metadata.is_dir() {
        return false;
    }
    let src_key = fs::canonicalize(src).unwrap_or_else(|_| src.to_path_buf());
    let dest_key =
        fs::canonicalize(destination_dir).unwrap_or_else(|_| destination_dir.to_path_buf());
    dest_key == src_key || dest_key.starts_with(&src_key)
}

fn prepare_directory(dir: &Path) -> Result<()> {
    if dir.as_os_str().is_empty() {
        bail!("destination directory is empty");
    }
    match fs::metadata(dir) {
        Ok(metadata) if metadata.is_dir() => Ok(()),
        Ok(_) => bail!("destination is not a directory: {}", dir.display()),
        Err(err) if err.kind() == ErrorKind::NotFound => {
            fs::create_dir_all(dir).with_context(|| format!("failed to create {}", dir.display()))
        }
        Err(err) => Err(err).with_context(|| format!("failed to inspect {}", dir.display())),
    }
}

fn path_occupied(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok()
}

fn is_cross_device(err: &io::Error) -> bool {
    err.kind() == ErrorKind::CrossesDevices || err.raw_os_error() == Some(18)
}

fn lexical_absolute(path: &Path) -> Option<PathBuf> {
    if path.as_os_str().is_empty() {
        return None;
    }
    let expanded = expand_home(path);
    let absolute = if expanded.is_absolute() {
        expanded
    } else {
        env::current_dir()
            .map(|cwd| cwd.join(&expanded))
            .unwrap_or(expanded)
    };
    let normalized = normalize_lexical(&absolute);
    if normalized.as_os_str().is_empty() {
        None
    } else {
        Some(normalized)
    }
}

fn expand_home(path: &Path) -> PathBuf {
    let Some(raw) = path.to_str() else {
        return path.to_path_buf();
    };
    if raw == "~" {
        return dirs::home_dir().unwrap_or_else(|| path.to_path_buf());
    }
    if let Some(rest) = raw.strip_prefix("~/")
        && let Some(home) = dirs::home_dir()
    {
        return home.join(rest);
    }
    path.to_path_buf()
}

fn normalize_lexical(path: &Path) -> PathBuf {
    let mut normalized = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => match normalized.components().next_back() {
                Some(Component::Normal(_)) => {
                    normalized.pop();
                }
                Some(Component::ParentDir) | None => normalized.push(".."),
                Some(Component::RootDir | Component::CurDir | Component::Prefix(_)) => {}
            },
            other => normalized.push(other.as_os_str()),
        }
    }
    normalized
}

fn paths_equivalent(left: &Path, right: &Path) -> bool {
    if left == right {
        return true;
    }
    match (fs::canonicalize(left), fs::canonicalize(right)) {
        (Ok(left), Ok(right)) => left == right,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;
    use std::fs;
    use std::path::{Path, PathBuf};
    #[cfg(unix)]
    use std::process::Command;

    use super::*;
    use crate::model::ItemAction;

    fn touch(path: &Path, bytes: &[u8]) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(path, bytes).unwrap();
    }

    fn assert_zip(path: &Path) {
        let bytes = fs::read(path).unwrap();
        assert!(bytes.len() > 4, "{}", path.display());
        assert_eq!(&bytes[..2], b"PK");
    }

    #[cfg(unix)]
    fn zip_tools_ready() -> bool {
        Path::new("/usr/bin/unzip").is_file() && Path::new("/usr/bin/zip").is_file()
    }

    #[cfg(unix)]
    fn unzip_list(path: &Path) -> String {
        let output = Command::new("/usr/bin/unzip")
            .arg("-l")
            .arg(path)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8_lossy(&output.stdout).into_owned()
    }

    #[cfg(unix)]
    fn unzip_entry(path: &Path, name: &str) -> Vec<u8> {
        let output = Command::new("/usr/bin/unzip")
            .arg("-p")
            .arg(path)
            .arg(name)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        output.stdout
    }

    fn count_of(change: BufferChange) -> usize {
        match change {
            BufferChange::Added(count)
            | BufferChange::AlreadyPresent(count)
            | BufferChange::Full(count) => count,
        }
    }

    #[test]
    fn file_buffer_is_send_and_sync() {
        fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<FileBuffer>();
    }

    #[test]
    fn buffer_dedup_toggle_remove_and_preserves_order() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("notes.txt");
        touch(&file, b"notes");
        let via_dot = dir.path().join("sub").join("..").join("notes.txt");
        #[cfg(unix)]
        let link = {
            let link = dir.path().join("alias.txt");
            std::os::unix::fs::symlink(&file, &link).unwrap();
            link
        };

        let buffer = FileBuffer::new();
        assert!(buffer.is_empty());
        assert_eq!(buffer.add(file.clone()), BufferChange::Added(1));
        assert_eq!(buffer.add(via_dot), BufferChange::AlreadyPresent(1));
        #[cfg(unix)]
        {
            assert_eq!(buffer.add(link.clone()), BufferChange::AlreadyPresent(1));
            assert!(buffer.contains(&link));
        }
        assert_eq!(buffer.paths(), vec![lexical_absolute(&file).unwrap()]);

        let second = dir.path().join("b.txt");
        let third = dir.path().join("c.txt");
        touch(&second, b"b");
        touch(&third, b"c");
        assert_eq!(buffer.add(second.clone()), BufferChange::Added(2));
        assert_eq!(buffer.add(third.clone()), BufferChange::Added(3));
        assert!(buffer.remove(&second));
        assert!(!buffer.contains(&second));
        assert_eq!(
            buffer.paths(),
            vec![
                lexical_absolute(&file).unwrap(),
                lexical_absolute(&third).unwrap()
            ]
        );
        assert_eq!(buffer.toggle(third.clone()), BufferToggle::Removed(1));
        assert_eq!(buffer.toggle(third.clone()), BufferToggle::Added(2));
        assert_eq!(buffer.clear(), 2);
        assert!(buffer.is_empty());
        assert!(!buffer.remove(&file));

        let home = dirs::home_dir().unwrap();
        let tilde = PathBuf::from("~/spark-buffer-does-not-exist");
        assert_eq!(buffer.add(tilde), BufferChange::Added(1));
        assert_eq!(
            buffer.paths(),
            vec![home.join("spark-buffer-does-not-exist")]
        );
        assert_eq!(buffer.add(PathBuf::new()), BufferChange::AlreadyPresent(1));
        assert_eq!(buffer.toggle(PathBuf::new()), BufferToggle::Full(1));
        assert_eq!(buffer.len(), 1);
    }

    #[test]
    fn buffer_enforces_capacity_without_dropping_existing_paths() {
        let dir = tempfile::tempdir().unwrap();
        let buffer = FileBuffer::new();
        for index in 0..MAX_BUFFERED_FILES {
            let change = buffer.add(dir.path().join(format!("f{index}")));
            assert_eq!(change, BufferChange::Added(index + 1));
        }
        assert_eq!(
            buffer.add(dir.path().join("overflow")),
            BufferChange::Full(MAX_BUFFERED_FILES)
        );
        assert_eq!(
            buffer.add(dir.path().join("f0")),
            BufferChange::AlreadyPresent(MAX_BUFFERED_FILES)
        );
        assert_eq!(
            buffer.toggle(dir.path().join("f0")),
            BufferToggle::Removed(MAX_BUFFERED_FILES - 1)
        );
        assert_eq!(
            buffer.toggle(dir.path().join("overflow")),
            BufferToggle::Added(MAX_BUFFERED_FILES)
        );
        assert_eq!(
            buffer.toggle(dir.path().join("another")),
            BufferToggle::Full(MAX_BUFFERED_FILES)
        );
        assert_eq!(buffer.len(), MAX_BUFFERED_FILES);
    }

    #[test]
    fn buffer_prunes_missing_paths_and_broken_symlinks() {
        let dir = tempfile::tempdir().unwrap();
        let keep = dir.path().join("keep.txt");
        let gone = dir.path().join("gone.txt");
        let later = dir.path().join("later.txt");
        touch(&keep, b"keep");
        touch(&gone, b"gone");
        touch(&later, b"later");

        let buffer = FileBuffer::new();
        for path in [&keep, &gone, &later] {
            assert!(matches!(buffer.add(path.clone()), BufferChange::Added(_)));
        }
        #[cfg(unix)]
        let (linked, broken, other, other_link) = {
            let linked = dir.path().join("linked.txt");
            std::os::unix::fs::symlink(&keep, &linked).unwrap();
            let broken = dir.path().join("broken.txt");
            std::os::unix::fs::symlink("missing-target", &broken).unwrap();
            let other = dir.path().join("other.txt");
            let other_link = dir.path().join("other-link.txt");
            touch(&other, b"other");
            std::os::unix::fs::symlink(&other, &other_link).unwrap();
            assert!(matches!(buffer.add(broken.clone()), BufferChange::Added(_)));
            assert!(matches!(
                buffer.add(other_link.clone()),
                BufferChange::Added(_)
            ));
            // A symlink to a path already queued is the same file, not a second entry.
            assert_eq!(
                buffer.add(linked.clone()),
                BufferChange::AlreadyPresent(buffer.len())
            );
            (linked, broken, other, other_link)
        };
        fs::remove_file(&gone).unwrap();
        assert!(!gone.exists());
        #[cfg(unix)]
        {
            assert_eq!(buffer.prune_missing(), 2);
            assert_eq!(
                buffer.paths(),
                vec![
                    lexical_absolute(&keep).unwrap(),
                    lexical_absolute(&later).unwrap(),
                    lexical_absolute(&other_link).unwrap()
                ]
            );
            assert!(!buffer.contains(&gone));
            assert!(!buffer.contains(&broken));
            assert!(buffer.contains(&linked));
            assert!(buffer.contains(&other));
        }
        #[cfg(not(unix))]
        {
            assert_eq!(buffer.prune_missing(), 1);
            assert_eq!(
                buffer.paths(),
                vec![
                    lexical_absolute(&keep).unwrap(),
                    lexical_absolute(&later).unwrap()
                ]
            );
            assert!(!buffer.contains(&gone));
        }
        assert_eq!(buffer.prune_missing(), 0);
    }

    #[test]
    fn buffer_add_is_thread_safe_and_capped() {
        let dir = tempfile::tempdir().unwrap();
        let buffer = FileBuffer::new();
        std::thread::scope(|scope| {
            for thread in 0..8 {
                let buffer = &buffer;
                let dir = dir.path();
                scope.spawn(move || {
                    for index in 0..20 {
                        let change = buffer.add(dir.join(format!("{thread}-{index}")));
                        assert!(count_of(change) <= MAX_BUFFERED_FILES);
                    }
                });
            }
        });
        let mut paths = buffer.paths();
        assert_eq!(paths.len(), MAX_BUFFERED_FILES);
        paths.sort();
        paths.dedup();
        assert_eq!(paths.len(), MAX_BUFFERED_FILES);
    }

    #[test]
    fn copy_absolute_and_short_paths_join_with_newlines() {
        let home = dirs::home_dir().unwrap();
        let home_path = home.join("Documents").join("notes.txt");
        let outside = PathBuf::from("/tmp/spark file buffer.txt");
        let outcome = execute_batch_action(
            &[home_path.clone(), outside.clone()],
            BatchAction::CopyAbsolutePaths,
        )
        .unwrap();
        let text = outcome.copy_text.unwrap();
        assert_eq!(
            text,
            format!("{}\n{}", home_path.display(), outside.display())
        );
        assert!(!text.ends_with('\n'));
        assert_eq!(outcome.toast.as_deref(), Some("Copied 2 absolute paths"));
        assert!(outcome.created_path.is_none());
        assert!(!outcome.should_clear_buffer);

        let short =
            execute_batch_action(&[home_path, outside.clone()], BatchAction::CopyShortPaths)
                .unwrap();
        assert_eq!(
            short.copy_text.as_deref(),
            Some(&*format!("~/Documents/notes.txt\n{}", outside.display()))
        );
        assert_eq!(short.toast.as_deref(), Some("Copied 2 short paths"));

        let cleared = execute_batch_action(&[], BatchAction::ClearBuffer).unwrap();
        assert!(cleared.should_clear_buffer);
        assert_eq!(
            cleared.toast.as_deref(),
            Some("File buffer is already empty")
        );
    }

    #[cfg(unix)]
    #[test]
    fn archive_zip_packs_real_files_and_never_overwrites() {
        if !zip_tools_ready() {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let notes = dir.path().join("my notes.txt");
        let folder = dir.path().join("folder");
        touch(&notes, b"alpha");
        touch(&folder.join("inner.txt"), b"beta");
        let out = dir.path().join("archives");
        touch(&out.join("Spark Archive.zip"), b"KEEPME");
        let paths = vec![notes, folder];

        let first = execute_batch_action(
            &paths,
            BatchAction::ArchiveZip {
                destination_dir: out.clone(),
                archive_name: None,
            },
        )
        .unwrap();
        let numbered = first.created_path.unwrap();
        assert_eq!(numbered.file_name().unwrap(), "Spark Archive (2).zip");
        assert_eq!(fs::read(out.join("Spark Archive.zip")).unwrap(), b"KEEPME");
        assert_zip(&numbered);
        let listing = unzip_list(&numbered);
        assert!(listing.contains("my notes.txt"), "{listing}");
        assert!(listing.contains("inner.txt"), "{listing}");
        assert_eq!(
            first.toast.as_deref(),
            Some("Compressed 2 files into Spark Archive (2).zip")
        );
        assert!(!first.should_clear_buffer);

        let custom = execute_batch_action(
            &paths,
            BatchAction::ArchiveZip {
                destination_dir: out.clone(),
                archive_name: Some("Report".to_string()),
            },
        )
        .unwrap();
        let report = custom.created_path.unwrap();
        assert_eq!(report.file_name().unwrap(), "Report.zip");
        let report_bytes = fs::read(&report).unwrap();

        let escaped = execute_batch_action(
            &paths,
            BatchAction::ArchiveZip {
                destination_dir: out.clone(),
                archive_name: Some("../Report.zip".to_string()),
            },
        )
        .unwrap();
        let report_two = escaped.created_path.unwrap();
        assert_eq!(report_two.file_name().unwrap(), "Report (2).zip");
        assert_eq!(report_two.parent(), Some(out.as_path()));
        assert_eq!(fs::read(&report).unwrap(), report_bytes);

        let again = execute_batch_action(
            &paths,
            BatchAction::ArchiveZip {
                destination_dir: out.clone(),
                archive_name: None,
            },
        )
        .unwrap();
        assert_eq!(
            again.created_path.unwrap().file_name().unwrap(),
            "Spark Archive (3).zip"
        );
        assert_eq!(fs::read(out.join("Spark Archive.zip")).unwrap(), b"KEEPME");
    }

    #[cfg(unix)]
    #[test]
    fn archive_zip_disambiguates_duplicate_entry_names() {
        if !zip_tools_ready() {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let first = dir.path().join("one").join("a.txt");
        let second = dir.path().join("two").join("a.txt");
        touch(&first, b"one");
        touch(&second, b"two");
        let out = dir.path().join("out");
        let outcome = execute_batch_action(
            &[first, second],
            BatchAction::ArchiveZip {
                destination_dir: out,
                archive_name: Some("Dup.zip".to_string()),
            },
        )
        .unwrap();
        let zip = outcome.created_path.unwrap();
        assert_eq!(unzip_entry(&zip, "a.txt"), b"one");
        assert_eq!(unzip_entry(&zip, "a (2).txt"), b"two");
    }

    #[cfg(unix)]
    #[test]
    fn zip_fallback_writes_a_real_archive_over_a_reserved_file() {
        if !zip_tools_ready() {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let staging = dir.path().join("stage");
        touch(&staging.join("a.txt"), b"hi");
        let dest = dir.path().join("out.zip");
        touch(&dest, b"");
        run_zip(&staging, &dest).unwrap();
        assert_zip(&dest);
        assert!(unzip_list(&dest).contains("a.txt"));
    }

    #[test]
    fn copy_to_dir_never_overwrites_files_directories_or_symlinks() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("src");
        let dest = dir.path().join("dest");
        touch(&src.join("a.txt"), b"new");
        touch(&src.join("my notes.txt"), b"notes");
        touch(&src.join("pkg").join("nested.txt"), b"nested");
        #[cfg(unix)]
        std::os::unix::fs::symlink("rel-target", src.join("link")).unwrap();
        touch(&dest.join("a.txt"), b"old");
        touch(&dest.join("pkg").join("nested.txt"), b"keep-nested");

        #[cfg(unix)]
        let sources = vec![
            src.join("a.txt"),
            src.join("my notes.txt"),
            src.join("pkg"),
            src.join("link"),
        ];
        #[cfg(not(unix))]
        let sources = vec![src.join("a.txt"), src.join("my notes.txt"), src.join("pkg")];
        let outcome = execute_batch_action(
            &sources,
            BatchAction::CopyToDir {
                destination_dir: dest.clone(),
            },
        )
        .unwrap();
        assert_eq!(fs::read(dest.join("a.txt")).unwrap(), b"old");
        assert_eq!(fs::read(dest.join("my notes.txt")).unwrap(), b"notes");
        assert_eq!(
            fs::read(dest.join("pkg").join("nested.txt")).unwrap(),
            b"keep-nested"
        );
        #[cfg(unix)]
        assert_eq!(
            fs::read_link(dest.join("link")).unwrap(),
            PathBuf::from("rel-target")
        );
        assert_eq!(fs::read(src.join("a.txt")).unwrap(), b"new");
        let toast = outcome.toast.unwrap();
        #[cfg(unix)]
        {
            assert!(toast.contains("Copied 2 files"), "{toast}");
            assert!(toast.contains("skipped 2 existing"), "{toast}");
        }
        #[cfg(not(unix))]
        {
            assert!(toast.contains("Copied 1 file"), "{toast}");
            assert!(toast.contains("skipped 2 existing"), "{toast}");
        }
        assert!(!outcome.should_clear_buffer);

        let fresh = dir.path().join("fresh");
        execute_batch_action(
            &[src.join("pkg")],
            BatchAction::CopyToDir {
                destination_dir: fresh.clone(),
            },
        )
        .unwrap();
        assert_eq!(
            fs::read(fresh.join("pkg").join("nested.txt")).unwrap(),
            b"nested"
        );
    }

    #[test]
    fn copy_refuses_to_put_a_directory_inside_itself() {
        let dir = tempfile::tempdir().unwrap();
        let tree = dir.path().join("tree");
        touch(&tree.join("a.txt"), b"a");
        let error = execute_batch_action(
            std::slice::from_ref(&tree),
            BatchAction::CopyToDir {
                destination_dir: tree.clone(),
            },
        )
        .unwrap_err();
        assert!(error.to_string().contains("into itself"), "{error}");
        assert_eq!(fs::read(tree.join("a.txt")).unwrap(), b"a");
        assert!(!tree.join("tree").exists());
    }

    #[test]
    fn move_to_dir_renames_without_overwriting() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("src");
        let dest = dir.path().join("dest");
        touch(&src.join("same.txt"), b"new");
        touch(&src.join("fresh.txt"), b"fresh");
        touch(&dest.join("same.txt"), b"old");

        let outcome = execute_batch_action(
            &[src.join("same.txt"), src.join("fresh.txt")],
            BatchAction::MoveToDir {
                destination_dir: dest.clone(),
            },
        )
        .unwrap();
        assert_eq!(fs::read(dest.join("same.txt")).unwrap(), b"old");
        assert_eq!(fs::read(src.join("same.txt")).unwrap(), b"new");
        assert_eq!(fs::read(dest.join("fresh.txt")).unwrap(), b"fresh");
        assert!(!src.join("fresh.txt").exists());
        let toast = outcome.toast.unwrap();
        assert!(toast.contains("Moved 1 file"), "{toast}");
        assert!(toast.contains("skipped 1 existing"), "{toast}");

        let folder = src.join("folder");
        touch(&folder.join("nested.txt"), b"n");
        execute_batch_action(
            std::slice::from_ref(&folder),
            BatchAction::MoveToDir {
                destination_dir: dest.clone(),
            },
        )
        .unwrap();
        assert_eq!(
            fs::read(dest.join("folder").join("nested.txt")).unwrap(),
            b"n"
        );
        assert!(!folder.exists());
    }

    #[test]
    fn move_falls_back_to_copy_without_overwriting() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("folder");
        touch(&src.join("n.txt"), b"n");
        let dest_parent = dir.path().join("dest");
        fs::create_dir(&dest_parent).unwrap();
        let moved = move_one_inner(&src, &dest_parent.join("folder"), true).unwrap();
        assert_eq!(moved, TransferEffect::Done);
        assert!(!src.exists());
        assert_eq!(
            fs::read(dest_parent.join("folder").join("n.txt")).unwrap(),
            b"n"
        );

        let src_file = dir.path().join("src.txt");
        touch(&src_file, b"new");
        touch(&dest_parent.join("src.txt"), b"old");
        let skipped = move_one_inner(&src_file, &dest_parent.join("src.txt"), true).unwrap();
        assert_eq!(skipped, TransferEffect::Skipped);
        assert_eq!(fs::read(&src_file).unwrap(), b"new");
        assert_eq!(fs::read(dest_parent.join("src.txt")).unwrap(), b"old");
    }

    #[test]
    fn batch_items_render_plugin_actions() {
        let dir = tempfile::tempdir().unwrap();
        let buffer = FileBuffer::new();
        assert!(buffer.batch_items(None, true).is_empty());
        let names = ["a.txt", "b.txt", "c.txt"];
        for name in names {
            let path = dir.path().join(name);
            touch(&path, b"x");
            assert!(matches!(buffer.add(path), BufferChange::Added(_)));
        }
        let target = dir.path().join("out");
        let items = buffer.batch_items(Some(&target), true);
        let titles = items
            .iter()
            .map(|item| item.title.as_str())
            .collect::<Vec<_>>();
        assert_eq!(
            titles,
            vec![
                "Copy 3 Paths",
                "Copy 3 Short Paths",
                "Open 3 Files",
                "Open 3 Files in VS Code",
                "Reveal 3 Files in Finder",
                "Compress 3 Files to Zip",
                "Copy 3 Files to out",
                "Move 3 Files to out",
                "Clear Buffer (3 files)",
            ]
        );
        assert_eq!(items[0].subtitle, "a.txt, b.txt, c.txt");
        assert!(items.windows(2).all(|pair| pair[0].score > pair[1].score));
        for item in &items {
            match &item.primary_action {
                ItemAction::ExecutePlugin {
                    plugin_id,
                    action_id,
                    payload,
                } => {
                    assert_eq!(plugin_id, FILE_BUFFER_PLUGIN_ID);
                    assert_eq!(item.id, format!("{FILE_BUFFER_PLUGIN_ID}:{action_id}"));
                    assert_eq!(item.kind, ItemKind::Plugin);
                    let action = parse_batch_action(action_id, payload).unwrap();
                    assert_eq!(action.action_id(), action_id.as_str());
                }
                other => panic!("expected plugin action, got {other:?}"),
            }
        }
        let zip = parse_batch_action("archive_zip", payload_of(&items[5])).unwrap();
        assert_eq!(
            zip,
            BatchAction::ArchiveZip {
                destination_dir: target.clone(),
                archive_name: None,
            }
        );
        let vscode = parse_batch_action("open_all_in_app", payload_of(&items[3])).unwrap();
        assert_eq!(
            vscode,
            BatchAction::OpenAllInApp {
                app: VS_CODE_APP_NAME.to_string(),
            }
        );

        let plain = buffer.batch_items(None, false);
        let plain_titles = plain
            .iter()
            .map(|item| item.title.as_str())
            .collect::<Vec<_>>();
        assert_eq!(
            plain_titles,
            vec![
                "Copy 3 Paths",
                "Copy 3 Short Paths",
                "Open 3 Files",
                "Reveal 3 Files in Finder",
                "Compress 3 Files to Zip",
                "Clear Buffer (3 files)",
            ]
        );
        let parent_zip = parse_batch_action("archive_zip", payload_of(&plain[4])).unwrap();
        assert_eq!(
            parent_zip,
            BatchAction::ArchiveZip {
                destination_dir: dir.path().to_path_buf(),
                archive_name: None,
            }
        );

        let one = FileBuffer::new();
        let note = dir.path().join("note.txt");
        touch(&note, b"n");
        assert!(matches!(one.add(note), BufferChange::Added(1)));
        let singular = one
            .batch_items(None, true)
            .into_iter()
            .map(|item| item.title)
            .collect::<Vec<_>>();
        assert_eq!(
            singular,
            vec![
                "Copy 1 Path".to_string(),
                "Copy 1 Short Path".to_string(),
                "Open 1 File".to_string(),
                "Open 1 File in VS Code".to_string(),
                "Reveal 1 File in Finder".to_string(),
                "Compress 1 File to Zip".to_string(),
                "Clear Buffer (1 file)".to_string(),
            ]
        );
    }

    #[test]
    fn file_summary_lists_the_first_three_names() {
        let paths = vec![
            PathBuf::from("/tmp/a.txt"),
            PathBuf::from("/tmp/b.txt"),
            PathBuf::from("/tmp/c.txt"),
            PathBuf::from("/tmp/d.txt"),
        ];
        assert_eq!(file_summary(&paths), "a.txt, b.txt, c.txt, and 1 more");
    }

    #[test]
    fn batch_actions_round_trip_through_action_id() {
        let actions = [
            BatchAction::CopyAbsolutePaths,
            BatchAction::CopyShortPaths,
            BatchAction::OpenAll,
            BatchAction::OpenAllInApp {
                app: "Visual Studio Code".to_string(),
            },
            BatchAction::RevealAllInFinder,
            BatchAction::ArchiveZip {
                destination_dir: PathBuf::from("/tmp/out"),
                archive_name: Some("Spark Archive.zip".to_string()),
            },
            BatchAction::CopyToDir {
                destination_dir: PathBuf::from("/tmp/out"),
            },
            BatchAction::MoveToDir {
                destination_dir: PathBuf::from("/tmp/out"),
            },
            BatchAction::ClearBuffer,
        ];
        for action in actions {
            let payload = action.to_payload();
            let value: serde_json::Value = serde_json::from_str(&payload).unwrap();
            assert_eq!(value["type"], action.action_id());
            assert_eq!(
                parse_batch_action(action.action_id(), &payload).unwrap(),
                action
            );
        }
        assert_eq!(
            parse_batch_action("clear_buffer", "").unwrap(),
            BatchAction::ClearBuffer
        );
        assert!(parse_batch_action("archive_zip", "").is_err());
        let payload = BatchAction::OpenAll.to_payload();
        assert!(parse_batch_action("clear_buffer", &payload).is_err());
    }

    #[test]
    fn open_commands_are_argv_not_a_shell_string() {
        let path = PathBuf::from("/tmp/My File.txt");
        assert_eq!(
            open_all_args(std::slice::from_ref(&path)),
            vec![OsString::from("--"), OsString::from("/tmp/My File.txt")]
        );
        assert_eq!(
            open_in_app_args("Visual Studio Code", std::slice::from_ref(&path)),
            vec![
                OsString::from("-a"),
                OsString::from("Visual Studio Code"),
                OsString::from("--"),
                OsString::from("/tmp/My File.txt"),
            ]
        );
        assert_eq!(
            reveal_args(&[path]),
            vec![
                OsString::from("-R"),
                OsString::from("--"),
                OsString::from("/tmp/My File.txt"),
            ]
        );
    }

    fn payload_of(item: &SearchItem) -> &str {
        match &item.primary_action {
            ItemAction::ExecutePlugin { payload, .. } => payload,
            other => panic!("expected plugin action, got {other:?}"),
        }
    }
}
