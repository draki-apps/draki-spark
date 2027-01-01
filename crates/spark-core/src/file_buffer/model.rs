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

/// Maximum number of paths kept in a [`FileBuffer`].
pub const MAX_BUFFERED_FILES: usize = 64;

/// Plugin id used by batch rows so a `PluginHub` can dispatch them later.
pub const FILE_BUFFER_PLUGIN_ID: &str = "file-buffer";

pub(super) const VS_CODE_APP_NAME: &str = "Visual Studio Code";
pub(super) const DEFAULT_ARCHIVE_NAME: &str = "Spark Archive.zip";
pub(super) const OPEN_BIN: &str = "/usr/bin/open";
pub(super) const DITTO_BIN: &str = "/usr/bin/ditto";
pub(super) const ZIP_BIN: &str = "/usr/bin/zip";

#[cfg(target_os = "macos")]
pub(super) const RENAME_EXCL: u32 = 0x0000_0004;

#[cfg(target_os = "macos")]
unsafe extern "C" {
    pub(super) fn renamex_np(from: *const c_char, to: *const c_char, flags: u32) -> i32;
}

/// Thread-safe, capped queue of normalized file and directory paths.
#[derive(Debug)]
pub struct FileBuffer {
    pub(super) entries: Mutex<Vec<PathBuf>>,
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

    pub(super) fn lock(&self) -> std::sync::MutexGuard<'_, Vec<PathBuf>> {
        self.entries.lock().unwrap_or_else(|err| err.into_inner())
    }
}

impl Default for FileBuffer {
    fn default() -> Self {
        Self::new()
    }
}
