//! SQLite-backed clipboard history for text and images, with pinned items,
//! password-manager filtering, and optional OCR text.

mod actions;
mod hash;
mod history;
mod image_io;
mod image_pasteboard;
mod mutate;
mod pasteboard_policy;
mod rows;
mod schema;
mod timefmt;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_security_and_actions;

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use anyhow::Context;
use rusqlite::{Connection, OptionalExtension, params};

use crate::model::SearchItem;

pub use actions::ClipboardActionEffect;
use image_io::{referenced_image_paths, unpinned_image_paths};
pub use pasteboard_policy::{
    MACOS_EXCLUDED_PASTEBOARD_TYPES, WINDOWS_CAN_INCLUDE_HISTORY_FORMAT,
    WINDOWS_EXCLUDE_MONITOR_FORMAT, has_excluded_macos_pasteboard_type,
    is_excluded_macos_pasteboard_type, is_excluded_windows_clipboard, pasteboard_text_due,
    record_watched_image, record_watched_text,
};
use rows::{like_pattern, map_row, stored_image_preview};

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

    /// Stores `content` unless it is blank or copied from an excluded password manager.
    ///
    /// Returns `false` when the clip is ignored. Duplicate content is kept as one row and
    /// moved to the top by refreshing `created_at`. Unpinned history is capped at 1,000 rows.
    pub fn record(&self, content: &str, source_app: Option<&str>) -> anyhow::Result<bool> {
        mutate::record(self, content, source_app)
    }

    /// Stores a PNG screenshot unless the bytes are empty or the source is a password manager.
    ///
    /// Duplicate images are identified by the SHA-256 of `png_bytes`. A repeat refreshes
    /// `created_at` and does not write the file again. The PNG is stored at
    /// `<db_dir>/clipboard-images/<sha256>.png`. Returns the row id, or `None` when ignored.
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
    ///
    /// Duplicate images refresh `created_at` in place and return `Ok(None)`.
    pub fn record_new_image(
        &self,
        png_bytes: &[u8],
        width: u32,
        height: u32,
        source_app: Option<&str>,
    ) -> anyhow::Result<Option<(i64, PathBuf)>> {
        mutate::record_new_image(self, png_bytes, width, height, source_app)
    }

    /// Places a stored PNG file back onto the OS clipboard (`public.png` on macOS,
    /// `DataObject` bitmap + `PNG` on Windows, `wl-copy` / `xclip` on Linux).
    pub fn write_png_to_os_clipboard(path: &Path) -> anyhow::Result<()> {
        image_pasteboard::write_png_to_os_clipboard(path)
    }

    /// Returns the managed PNG path for an image entry, if present.
    pub fn image_path(&self, id: i64) -> anyhow::Result<Option<PathBuf>> {
        let path: Option<Option<String>> = self
            .lock()
            .query_row(
                "SELECT image_path FROM clipboard_entries WHERE id = ?1 AND entry_kind = 'image'",
                [id],
                |row| row.get(0),
            )
            .optional()
            .context("failed to read clipboard image path")?;
        Ok(path
            .flatten()
            .filter(|candidate| !candidate.is_empty() && self.is_managed_image_path(candidate))
            .map(PathBuf::from))
    }

    /// Fills OCR text after a background recognition pass.
    ///
    /// Image rows also refresh `content` and `preview` so later searches show the new text.
    /// Text rows keep their original clip and only store `ocr_text`.
    pub fn update_ocr_text(&self, entry_id: i64, ocr_text: &str) -> anyhow::Result<()> {
        let ocr = ocr_text.trim();
        let conn = self.lock();
        let row: Option<(String, i64, i64)> = conn
            .query_row(
                "SELECT entry_kind, image_width, image_height
                 FROM clipboard_entries WHERE id = ?1",
                [entry_id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .optional()
            .context("failed to read clipboard entry for OCR update")?;
        let Some((kind, width, height)) = row else {
            anyhow::bail!("clipboard entry {entry_id} was not found");
        };
        if kind == "image" {
            let preview = stored_image_preview(
                ocr,
                u32::try_from(width).unwrap_or(0),
                u32::try_from(height).unwrap_or(0),
            );
            conn.execute(
                "UPDATE clipboard_entries
                 SET ocr_text = ?1, content = ?1, preview = ?2
                 WHERE id = ?3",
                params![ocr, preview, entry_id],
            )
            .context("failed to update clipboard OCR text")?;
        } else {
            conn.execute(
                "UPDATE clipboard_entries SET ocr_text = ?1 WHERE id = ?2",
                params![ocr, entry_id],
            )
            .context("failed to update clipboard OCR text")?;
        }
        Ok(())
    }

    /// Returns pinned clips first, then newest-first. An empty query lists recent history.
    ///
    /// Matches clipboard text, recognized image text, and the source app name.
    pub fn search(&self, query: &str, limit: usize) -> anyhow::Result<Vec<SearchItem>> {
        if limit == 0 {
            return Ok(Vec::new());
        }
        let trimmed = query.trim();
        let pattern = like_pattern(trimmed);
        let conn = self.lock();
        let mut statement = conn
            .prepare(
                "SELECT id, content, preview, source_app, pinned, created_at,
                        entry_kind, image_path, image_width, image_height, ocr_text
                 FROM clipboard_entries
                 WHERE ?1 = ''
                    OR content LIKE ?2 ESCAPE '\\'
                    OR ocr_text LIKE ?2 ESCAPE '\\'
                    OR IFNULL(source_app, '') LIKE ?2 ESCAPE '\\'
                 ORDER BY pinned DESC, created_at DESC, id DESC
                 LIMIT ?3",
            )
            .context("failed to prepare clipboard search")?;
        let rows = statement
            .query_map(
                params![trimmed, pattern, i64::try_from(limit).unwrap_or(i64::MAX)],
                map_row,
            )
            .context("failed to query clipboard history")?;
        let mut items = Vec::new();
        for row in rows {
            items.push(row.context("failed to read clipboard row")?);
        }
        Ok(items)
    }

    /// Flips the pinned flag and returns the new value.
    pub fn toggle_pin(&self, id: i64) -> anyhow::Result<bool> {
        let conn = self.lock();
        let pinned: Option<i64> = conn
            .query_row(
                "SELECT pinned FROM clipboard_entries WHERE id = ?1",
                [id],
                |row| row.get(0),
            )
            .optional()
            .context("failed to read clipboard pin state")?;
        let Some(pinned) = pinned else {
            anyhow::bail!("clipboard entry {id} was not found");
        };
        let next = if pinned == 0 { 1 } else { 0 };
        conn.execute(
            "UPDATE clipboard_entries SET pinned = ?1 WHERE id = ?2",
            params![next, id],
        )
        .context("failed to update clipboard pin")?;
        Ok(next == 1)
    }

    /// Removes one clip. Missing ids are ignored. Unreferenced image files are deleted.
    pub fn delete(&self, id: i64) -> anyhow::Result<()> {
        let removed = {
            let conn = self.lock();
            let path: Option<Option<String>> = conn
                .query_row(
                    "SELECT image_path FROM clipboard_entries WHERE id = ?1",
                    [id],
                    |row| row.get(0),
                )
                .optional()
                .context("failed to read clipboard image path")?;
            conn.execute("DELETE FROM clipboard_entries WHERE id = ?1", [id])
                .context("failed to delete clipboard entry")?;
            match path.flatten() {
                Some(path) if !path.is_empty() => vec![path],
                _ => Vec::new(),
            }
        };
        self.remove_image_files(&removed)
    }

    /// Dispatches a built-in `plugin_id == "clipboard"` action (`toggle-pin`, `delete`,
    /// `clear-unpinned`, `copy-image`, `paste-image`).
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
        let (deleted, removed) = {
            let conn = self.lock();
            let paths = unpinned_image_paths(&conn)?;
            let deleted = conn
                .execute("DELETE FROM clipboard_entries WHERE pinned = 0", [])
                .context("failed to clear unpinned clipboard entries")?;
            (deleted, paths)
        };
        self.remove_image_files(&removed)?;
        Ok(deleted)
    }

    /// Deletes every clip, including pinned ones, and removes stored PNGs.
    pub fn clear(&self) -> anyhow::Result<()> {
        let removed = {
            let conn = self.lock();
            let paths = referenced_image_paths(&conn)?;
            conn.execute("DELETE FROM clipboard_entries", [])
                .context("failed to clear clipboard history")?;
            paths
        };
        self.remove_image_files(&removed)
    }

    /// Returns the number of stored clips.
    pub fn count(&self) -> anyhow::Result<usize> {
        let total: i64 = self
            .lock()
            .query_row("SELECT COUNT(*) FROM clipboard_entries", [], |row| {
                row.get(0)
            })
            .context("failed to count clipboard entries")?;
        Ok(usize::try_from(total).unwrap_or(0))
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Connection> {
        self.conn
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn is_managed_image_path(&self, path: &str) -> bool {
        let candidate = Path::new(path);
        candidate.starts_with(&self.image_dir)
            && candidate
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("png"))
    }

    fn remove_image_files(&self, paths: &[String]) -> anyhow::Result<()> {
        if paths.is_empty() {
            return Ok(());
        }
        let conn = self.lock();
        image_io::remove_unreferenced_images(&conn, &self.image_dir, paths)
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
