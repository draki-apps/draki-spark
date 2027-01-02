//! SQLite-backed clipboard history for text and images, with pinned items,
//! password-manager filtering, and optional OCR text.

mod actions;
mod hash;
mod history;
mod image_io;
mod image_pasteboard;
mod mutate;
mod ops;
mod pasteboard_policy;
mod rows;
mod schema;
mod timefmt;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_burst_and_bounds;
#[cfg(test)]
mod tests_security_and_actions;

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use anyhow::Context;
use rusqlite::Connection;

use crate::model::SearchItem;

pub use actions::ClipboardActionEffect;
use history::ClipRuntimeMeta;
pub use history::{
    MAX_IMAGE_CLIP_BYTES, MAX_TEXT_CLIP_BYTES, MAX_UNPINNED_ENTRIES, MAX_UNPINNED_TEXT_BYTES,
};
use image_io::is_safe_managed_png;
pub use pasteboard_policy::{
    MACOS_EXCLUDED_PASTEBOARD_TYPES, WINDOWS_CAN_INCLUDE_HISTORY_FORMAT,
    WINDOWS_EXCLUDE_MONITOR_FORMAT, has_excluded_macos_pasteboard_type,
    is_excluded_macos_pasteboard_type, is_excluded_windows_clipboard, pasteboard_text_due,
    record_watched_image, record_watched_text,
};

/// One remembered clipboard clip.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ClipboardEntry {
    pub id: i64,
    pub content: String,
    pub preview: String,
    pub source_app: Option<String>,
    pub pinned: bool,
    pub created_at: i64,
}

/// Thread-safe clipboard history. File-backed stores use SQLite WAL mode.
pub struct ClipboardStore {
    conn: Mutex<Connection>,
    runtime_meta: Mutex<ClipRuntimeMeta>,
    image_dir: PathBuf,
    ephemeral_images: bool,
}

impl Drop for ClipboardStore {
    fn drop(&mut self) {
        if !self.ephemeral_images {
            return;
        }
        let _ = std::fs::remove_dir_all(&self.image_dir);
    }
}

impl ClipboardStore {
    pub const PLUGIN_ID: &'static str = "clipboard";
    pub const ACTION_TOGGLE_PIN: &'static str = "toggle-pin";
    pub const ACTION_DELETE: &'static str = "delete";
    pub const ACTION_CLEAR_UNPINNED: &'static str = "clear-unpinned";
    pub const ACTION_COPY_IMAGE: &'static str = "copy-image";
    pub const ACTION_PASTE_IMAGE: &'static str = "paste-image";

    /// Opens or creates a clipboard database at `path`, including parent directories.
    pub fn open(path: &Path) -> anyhow::Result<Self> {
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent).with_context(|| {
                format!("failed to create clipboard directory {}", parent.display())
            })?;
        }
        let conn = Connection::open(path)
            .with_context(|| format!("failed to open clipboard database {}", path.display()))?;
        let image_dir = path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."))
            .join("clipboard-images");
        let store = schema::initialize(conn, true, image_dir, false)?;
        seed_from_fixture(&store)?;
        Ok(store)
    }

    /// Opens an in-memory database for tests and ephemeral sessions.
    pub fn open_in_memory() -> anyhow::Result<Self> {
        let conn =
            Connection::open_in_memory().context("failed to open in-memory clipboard database")?;
        let store = schema::initialize(conn, false, image_io::ephemeral_image_dir(), true)?;
        seed_from_fixture(&store)?;
        Ok(store)
    }

    pub fn default_excluded_apps() -> &'static [&'static str] {
        &[
            "1Password",
            "Keychain Access",
            "Passwords",
            "Bitwarden",
            "KeePassXC",
            "Dashlane",
            "LastPass",
        ]
    }

    /// Reports whether `source_app` matches an excluded password manager.
    pub fn is_excluded_app(source_app: &str) -> bool {
        history::is_excluded_app(source_app)
    }

    /// Stores `content` unless blank, over [`MAX_TEXT_CLIP_BYTES`], or copied from a password manager.
    ///
    /// Returns `false` when ignored. Consecutive identical copies short-circuit in O(1); non-head
    /// duplicates refresh `created_at` in place. Unpinned history is capped by [`MAX_UNPINNED_ENTRIES`]
    /// and [`MAX_UNPINNED_TEXT_BYTES`].
    pub fn record(&self, content: &str, source_app: Option<&str>) -> anyhow::Result<bool> {
        mutate::record(self, content, source_app)
    }

    /// Stores a PNG screenshot unless empty, over [`MAX_IMAGE_CLIP_BYTES`], or from a password manager.
    ///
    /// Duplicate images are identified by streaming SHA-256 of `png_bytes`. A repeat refreshes
    /// `created_at` (or coalesces in O(1) when already head) without rewriting `<sha256>.png`.
    pub fn record_image(
        &self,
        png_bytes: &[u8],
        width: u32,
        height: u32,
        source_app: Option<&str>,
        ocr_text: Option<&str>,
    ) -> anyhow::Result<Option<i64>> {
        mutate::record_image(self, png_bytes, width, height, source_app, ocr_text)
    }

    /// Stores a PNG screenshot and returns `Some((id, image_path))` only when a genuinely new
    /// image row is inserted (even when unpinned history is already at the 1,000-row cap).
    pub fn record_new_image(
        &self,
        png_bytes: &[u8],
        width: u32,
        height: u32,
        source_app: Option<&str>,
    ) -> anyhow::Result<Option<(i64, PathBuf)>> {
        mutate::record_new_image(self, png_bytes, width, height, source_app)
    }

    /// Places a stored PNG file back onto the OS clipboard.
    pub fn write_png_to_os_clipboard(path: &Path) -> anyhow::Result<()> {
        image_pasteboard::write_png_to_os_clipboard(path)
    }

    /// Returns the managed PNG path for an image entry, if present.
    pub fn image_path(&self, id: i64) -> anyhow::Result<Option<PathBuf>> {
        ops::image_path(self, id)
    }

    /// Fills OCR text after a background recognition pass.
    pub fn update_ocr_text(&self, entry_id: i64, ocr_text: &str) -> anyhow::Result<()> {
        ops::update_ocr_text(self, entry_id, ocr_text)
    }

    /// Returns pinned clips first, then newest-first. An empty query lists recent history.
    pub fn search(&self, query: &str, limit: usize) -> anyhow::Result<Vec<SearchItem>> {
        ops::search(self, query, limit)
    }

    /// Flips the pinned flag and returns the new value.
    pub fn toggle_pin(&self, id: i64) -> anyhow::Result<bool> {
        ops::toggle_pin(self, id)
    }

    /// Removes one clip. Missing ids are ignored. Unreferenced image files are deleted.
    pub fn delete(&self, id: i64) -> anyhow::Result<()> {
        ops::delete(self, id)
    }

    /// Dispatches a built-in `plugin_id == "clipboard"` action.
    pub fn execute_action(
        &self,
        item_id: &str,
        action_id: &str,
        payload: &str,
    ) -> anyhow::Result<ClipboardActionEffect> {
        actions::execute_action(self, item_id, action_id, payload)
    }

    /// Deletes all unpinned clips while preserving pinned items, removing unreferenced PNGs.
    pub fn clear_unpinned(&self) -> anyhow::Result<usize> {
        ops::clear_unpinned(self)
    }

    /// Deletes every clip, including pinned ones, and removes stored PNGs.
    pub fn clear(&self) -> anyhow::Result<()> {
        ops::clear(self)
    }

    /// Returns the number of stored clips.
    pub fn count(&self) -> anyhow::Result<usize> {
        ops::count(self)
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Connection> {
        self.conn
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn lock_meta(&self) -> std::sync::MutexGuard<'_, ClipRuntimeMeta> {
        self.runtime_meta
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn is_managed_image_path(&self, path: &str) -> bool {
        is_safe_managed_png(&self.image_dir, Path::new(path))
    }
}

fn seed_from_fixture(store: &ClipboardStore) -> anyhow::Result<()> {
    let Some(fixture) = crate::bdd_fixture::active() else {
        return Ok(());
    };
    if fixture.clipboard_seed().is_empty() || store.count()? > 0 {
        return Ok(());
    }
    let _ = fixture.seed_clipboard(store)?;
    Ok(())
}
