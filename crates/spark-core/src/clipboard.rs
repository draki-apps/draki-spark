//! SQLite-backed clipboard history for text and images, with pinned items,
//! password-manager filtering, and optional OCR text.

use std::collections::HashSet;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::Context;
use rusqlite::{Connection, OptionalExtension, params};

use crate::model::{ItemAction, ItemKind, NamedAction, SearchItem};

const MAX_UNPINNED_ENTRIES: i64 = 1000;
const PREVIEW_CHARS: usize = 80;
const PIN_SCORE_BIAS: i64 = 1_000_000_000_000_000;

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
        if !(self.ephemeral_images) {
            return;
        }
        let _ = std::fs::remove_dir_all(&self.image_dir);
    }
}

impl ClipboardStore {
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
        Self::initialize(conn, true, image_dir, false)
    }

    /// Opens an in-memory database for tests and ephemeral sessions.
    pub fn open_in_memory() -> anyhow::Result<Self> {
        let conn =
            Connection::open_in_memory().context("failed to open in-memory clipboard database")?;
        Self::initialize(conn, false, ephemeral_image_dir(), true)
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

    /// Stores `content` unless it is blank or copied from an excluded password manager.
    ///
    /// Returns `false` when the clip is ignored. Duplicate content is kept as one row and
    /// moved to the top by refreshing `created_at`. Unpinned history is capped at 1,000 rows.
    pub fn record(&self, content: &str, source_app: Option<&str>) -> anyhow::Result<bool> {
        if content.trim().is_empty() {
            return Ok(false);
        }
        if source_app.is_some_and(is_excluded_app) {
            return Ok(false);
        }

        let removed = {
            let mut conn = self.lock();
            let tx = conn
                .transaction()
                .context("failed to start clipboard transaction")?;
            let created_at = next_timestamp(&tx)?;
            let hash = content_hash(content);
            let preview = preview_text(content);
            let updated = tx
                .execute(
                    "UPDATE clipboard_entries
                     SET created_at = ?1, source_app = COALESCE(?2, source_app), preview = ?3
                     WHERE content_hash = ?4",
                    params![created_at, source_app, preview, hash],
                )
                .context("failed to refresh duplicate clipboard entry")?;
            if updated == 0 {
                tx.execute(
                    "INSERT INTO clipboard_entries (content, content_hash, preview, source_app, pinned, created_at)
                     VALUES (?1, ?2, ?3, ?4, 0, ?5)",
                    params![content, hash, preview, source_app, created_at],
                )
                .context("failed to insert clipboard entry")?;
            }
            let removed = prune_unpinned(&tx)?;
            tx.commit().context("failed to commit clipboard entry")?;
            removed
        };
        self.remove_image_files(&removed)?;
        Ok(true)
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
        if png_bytes.is_empty() || source_app.is_some_and(is_excluded_app) {
            return Ok(None);
        }
        let hash = sha256_hex(png_bytes);
        let path = self.image_dir.join(format!("{hash}.png"));
        let path_str = path.to_string_lossy().into_owned();
        let ocr = ocr_text.unwrap_or("").trim().to_string();
        let (id, removed) = {
            let mut conn = self.lock();
            write_png_atomic(&path, png_bytes)?;
            let tx = conn
                .transaction()
                .context("failed to start clipboard image transaction")?;
            let created_at = next_timestamp(&tx)?;
            let preview = stored_image_preview(&ocr, width, height);
            let updated = tx
                .execute(
                    "UPDATE clipboard_entries
                     SET created_at = ?1,
                         source_app = COALESCE(?2, source_app),
                         image_path = ?3,
                         image_width = CASE WHEN ?4 > 0 THEN ?4 ELSE image_width END,
                         image_height = CASE WHEN ?5 > 0 THEN ?5 ELSE image_height END,
                         ocr_text = CASE WHEN ?6 != '' THEN ?6 ELSE ocr_text END,
                         content = CASE WHEN ?6 != '' THEN ?6 ELSE content END,
                         preview = CASE WHEN ?6 != '' THEN ?7 ELSE preview END
                     WHERE content_hash = ?8",
                    params![
                        created_at,
                        source_app,
                        path_str,
                        i64::from(width),
                        i64::from(height),
                        ocr,
                        preview,
                        hash
                    ],
                )
                .context("failed to refresh duplicate clipboard image")?;
            let id = if updated == 0 {
                tx.execute(
                    "INSERT INTO clipboard_entries (
                        content, content_hash, preview, source_app, pinned, created_at,
                        entry_kind, image_path, image_width, image_height, ocr_text
                     ) VALUES (?1, ?2, ?3, ?4, 0, ?5, 'image', ?6, ?7, ?8, ?9)",
                    params![
                        ocr,
                        hash,
                        preview,
                        source_app,
                        created_at,
                        path_str,
                        i64::from(width),
                        i64::from(height),
                        ocr
                    ],
                )
                .context("failed to insert clipboard image")?;
                tx.last_insert_rowid()
            } else {
                tx.query_row(
                    "SELECT id FROM clipboard_entries WHERE content_hash = ?1",
                    [&hash],
                    |row| row.get(0),
                )
                .context("failed to read duplicate clipboard image id")?
            };
            let removed = prune_unpinned(&tx)?;
            tx.commit().context("failed to commit clipboard image")?;
            (id, removed)
        };
        self.remove_image_files(&removed)?;
        Ok(Some(id))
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

    fn initialize(
        conn: Connection,
        wal: bool,
        image_dir: PathBuf,
        ephemeral_images: bool,
    ) -> anyhow::Result<Self> {
        conn.busy_timeout(std::time::Duration::from_secs(2))
            .context("failed to set clipboard busy timeout")?;
        if wal {
            let mode: String = conn
                .query_row("PRAGMA journal_mode = WAL", [], |row| row.get(0))
                .context("failed to enable clipboard WAL mode")?;
            if !mode.eq_ignore_ascii_case("wal") {
                anyhow::bail!("clipboard journal mode was {mode}, expected wal");
            }
            conn.pragma_update(None, "synchronous", "NORMAL")
                .context("failed to set clipboard synchronous mode")?;
        }
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS clipboard_entries (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                content TEXT NOT NULL,
                content_hash TEXT NOT NULL UNIQUE,
                preview TEXT NOT NULL,
                source_app TEXT,
                pinned INTEGER NOT NULL DEFAULT 0,
                created_at INTEGER NOT NULL,
                entry_kind TEXT NOT NULL DEFAULT 'text',
                image_path TEXT,
                image_width INTEGER NOT NULL DEFAULT 0,
                image_height INTEGER NOT NULL DEFAULT 0,
                ocr_text TEXT NOT NULL DEFAULT ''
            );
            CREATE INDEX IF NOT EXISTS idx_clipboard_entries_order
                ON clipboard_entries (pinned DESC, created_at DESC, id DESC);",
        )
        .context("failed to create clipboard schema")?;
        ensure_image_columns(&conn)?;
        Ok(Self {
            conn: Mutex::new(conn),
            image_dir,
            ephemeral_images,
        })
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
        for path in paths {
            if !self.is_managed_image_path(path) {
                continue;
            }
            let still: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM clipboard_entries WHERE image_path = ?1",
                    [path],
                    |row| row.get(0),
                )
                .context("failed to check clipboard image references")?;
            if still == 0 {
                match std::fs::remove_file(path) {
                    Ok(()) => {}
                    Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
                    Err(err) => {
                        return Err(err)
                            .with_context(|| format!("failed to remove clipboard image {path}"));
                    }
                }
            }
        }
        Ok(())
    }
}

fn ephemeral_image_dir() -> PathBuf {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!(
        "spark-clipboard-images-{}-{}-{n}",
        std::process::id(),
        unix_now_millis()
    ))
}

fn ensure_image_columns(conn: &Connection) -> anyhow::Result<()> {
    let mut stmt = conn
        .prepare("PRAGMA table_info(clipboard_entries)")
        .context("failed to inspect clipboard schema")?;
    let names = stmt
        .query_map([], |row| row.get::<_, String>(1))
        .context("failed to read clipboard columns")?
        .collect::<Result<Vec<_>, _>>()
        .context("failed to collect clipboard columns")?;
    drop(stmt);
    let existing: HashSet<String> = names
        .into_iter()
        .map(|name| name.to_ascii_lowercase())
        .collect();
    const ADDITIONS: &[(&str, &str)] = &[
        ("entry_kind", "TEXT NOT NULL DEFAULT 'text'"),
        ("image_path", "TEXT"),
        ("image_width", "INTEGER NOT NULL DEFAULT 0"),
        ("image_height", "INTEGER NOT NULL DEFAULT 0"),
        ("ocr_text", "TEXT NOT NULL DEFAULT ''"),
    ];
    for (name, decl) in ADDITIONS {
        if existing.contains(*name) {
            continue;
        }
        let sql = format!("ALTER TABLE clipboard_entries ADD COLUMN {name} {decl}");
        if let Err(err) = conn.execute(&sql, []) {
            let message = err.to_string().to_ascii_lowercase();
            if message.contains("duplicate column") {
                continue;
            }
            return Err(err).with_context(|| format!("failed to add clipboard column {name}"));
        }
    }
    Ok(())
}

fn referenced_image_paths(conn: &Connection) -> anyhow::Result<Vec<String>> {
    let mut stmt = conn
        .prepare(
            "SELECT image_path FROM clipboard_entries
             WHERE image_path IS NOT NULL AND image_path != ''",
        )
        .context("failed to prepare clipboard image lookup")?;
    stmt.query_map([], |row| row.get(0))
        .context("failed to query clipboard image paths")?
        .collect::<Result<Vec<_>, _>>()
        .context("failed to read clipboard image paths")
}

fn is_excluded_app(source_app: &str) -> bool {
    let normalized = normalize_app_name(source_app);
    if normalized.is_empty() {
        return false;
    }
    ClipboardStore::default_excluded_apps()
        .iter()
        .any(|excluded| {
            let excluded = excluded.to_ascii_lowercase();
            normalized == excluded
                || normalized.starts_with(&(excluded.clone() + " "))
                || normalized.starts_with(&(excluded.clone() + "-"))
        })
}

fn normalize_app_name(source_app: &str) -> String {
    let normalized = source_app.trim().to_ascii_lowercase();
    normalized
        .strip_suffix(".app")
        .unwrap_or(&normalized)
        .trim()
        .to_string()
}

fn next_timestamp(tx: &rusqlite::Transaction<'_>) -> anyhow::Result<i64> {
    let max_created: i64 = tx
        .query_row(
            "SELECT COALESCE(MAX(created_at), 0) FROM clipboard_entries",
            [],
            |row| row.get(0),
        )
        .context("failed to read clipboard timestamps")?;
    Ok(unix_now_millis().max(max_created.saturating_add(1)))
}

fn prune_unpinned(tx: &rusqlite::Transaction<'_>) -> anyhow::Result<Vec<String>> {
    let mut stmt = tx
        .prepare(
            "SELECT image_path FROM clipboard_entries
             WHERE pinned = 0
               AND image_path IS NOT NULL
               AND image_path != ''
               AND id NOT IN (
                   SELECT id FROM clipboard_entries
                   WHERE pinned = 0
                   ORDER BY created_at DESC, id DESC
                   LIMIT ?1
               )",
        )
        .context("failed to prepare clipboard prune")?;
    let paths = stmt
        .query_map([MAX_UNPINNED_ENTRIES], |row| row.get::<_, String>(0))
        .context("failed to query clipboard rows over the history cap")?
        .collect::<Result<Vec<_>, _>>()
        .context("failed to read clipboard rows over the history cap")?;
    drop(stmt);
    tx.execute(
        "DELETE FROM clipboard_entries
         WHERE pinned = 0
           AND id NOT IN (
               SELECT id FROM clipboard_entries
               WHERE pinned = 0
               ORDER BY created_at DESC, id DESC
               LIMIT ?1
           )",
        [MAX_UNPINNED_ENTRIES],
    )
    .context("failed to enforce clipboard history cap")?;
    Ok(paths)
}

fn unix_now_millis() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| i64::try_from(duration.as_millis()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

fn content_hash(content: &str) -> String {
    const OFFSET: u64 = 0xcbf29ce484222325;
    const PRIME: u64 = 0x100000001b3;
    let mut high = OFFSET;
    let mut low = 0x84222325cbf29ce4;
    for byte in content.as_bytes() {
        high ^= u64::from(*byte);
        high = high.wrapping_mul(PRIME);
        low ^= u64::from(*byte);
        low = low.wrapping_mul(PRIME ^ 0x9e3779b97f4a7c15);
    }
    format!("{high:016x}{low:016x}{:08x}", content.len() as u32)
}

fn sha256_hex(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut state = [
        0x6a09e667u32,
        0xbb67ae85,
        0x3c6ef372,
        0xa54ff53a,
        0x510e527f,
        0x9b05688c,
        0x1f83d9ab,
        0x5be0cd19,
    ];
    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut msg = Vec::with_capacity(data.len() + 72);
    msg.extend_from_slice(data);
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());
    for chunk in msg.as_chunks::<64>().0 {
        let mut schedule = [0u32; 64];
        for (slot, word) in schedule.iter_mut().zip(chunk.as_chunks::<4>().0) {
            *slot = u32::from_be_bytes(*word);
        }
        for index in 16..64 {
            let s0 = schedule[index - 15].rotate_right(7)
                ^ schedule[index - 15].rotate_right(18)
                ^ (schedule[index - 15] >> 3);
            let s1 = schedule[index - 2].rotate_right(17)
                ^ schedule[index - 2].rotate_right(19)
                ^ (schedule[index - 2] >> 10);
            schedule[index] = schedule[index - 16]
                .wrapping_add(s0)
                .wrapping_add(schedule[index - 7])
                .wrapping_add(s1);
        }
        let mut a = state[0];
        let mut b = state[1];
        let mut c = state[2];
        let mut d = state[3];
        let mut e = state[4];
        let mut f = state[5];
        let mut g = state[6];
        let mut h = state[7];
        for index in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let choice = (e & f) ^ ((!e) & g);
            let temp1 = h
                .wrapping_add(s1)
                .wrapping_add(choice)
                .wrapping_add(K[index])
                .wrapping_add(schedule[index]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let majority = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(majority);
            h = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }
        state[0] = state[0].wrapping_add(a);
        state[1] = state[1].wrapping_add(b);
        state[2] = state[2].wrapping_add(c);
        state[3] = state[3].wrapping_add(d);
        state[4] = state[4].wrapping_add(e);
        state[5] = state[5].wrapping_add(f);
        state[6] = state[6].wrapping_add(g);
        state[7] = state[7].wrapping_add(h);
    }
    let mut encoded = String::with_capacity(64);
    for word in state {
        encoded.push_str(&format!("{word:08x}"));
    }
    encoded
}

fn preview_text(content: &str) -> String {
    let first_line = content
        .split(['\n', '\r'])
        .find(|line| !line.trim().is_empty())
        .unwrap_or(content);
    let collapsed = first_line.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.chars().count() <= PREVIEW_CHARS {
        return collapsed;
    }
    let truncated: String = collapsed.chars().take(PREVIEW_CHARS - 1).collect();
    format!("{truncated}…")
}

fn stored_image_preview(ocr: &str, width: u32, height: u32) -> String {
    if ocr.is_empty() {
        format!("Screenshot / Image ({width}×{height})")
    } else {
        preview_text(ocr)
    }
}

fn like_pattern(query: &str) -> String {
    let mut escaped = String::with_capacity(query.len());
    for ch in query.chars() {
        if matches!(ch, '\\' | '%' | '_') {
            escaped.push('\\');
        }
        escaped.push(ch);
    }
    format!("%{escaped}%")
}

fn map_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<SearchItem> {
    let id: i64 = row.get(0)?;
    let content: String = row.get(1)?;
    let preview: String = row.get(2)?;
    let source_app: Option<String> = row.get(3)?;
    let pinned_flag: i64 = row.get(4)?;
    let created_at: i64 = row.get(5)?;
    let entry_kind: String = row.get(6)?;
    let image_path: Option<String> = row.get(7)?;
    let image_width: i64 = row.get(8)?;
    let image_height: i64 = row.get(9)?;
    let ocr_text: String = row.get(10)?;
    if entry_kind == "image" {
        return Ok(image_item(
            id,
            source_app.as_deref(),
            pinned_flag != 0,
            created_at,
            image_path.as_deref().unwrap_or(""),
            u32::try_from(image_width).unwrap_or(0),
            u32::try_from(image_height).unwrap_or(0),
            &ocr_text,
        ));
    }
    Ok(clipboard_item(
        id,
        &content,
        &preview,
        source_app.as_deref(),
        pinned_flag != 0,
        created_at,
    ))
}

fn clipboard_item(
    id: i64,
    content: &str,
    preview: &str,
    source_app: Option<&str>,
    pinned: bool,
    created_at: i64,
) -> SearchItem {
    let title = if preview.is_empty() {
        content.to_string()
    } else {
        preview.to_string()
    };
    let subtitle = match (source_app, pinned) {
        (Some(app), true) => format!("{app} · Pinned"),
        (Some(app), false) => app.to_string(),
        (None, true) => "Pinned clipboard item".to_string(),
        (None, false) => "Clipboard".to_string(),
    };
    let score = if pinned {
        created_at.saturating_add(PIN_SCORE_BIAS)
    } else {
        created_at
    };
    SearchItem {
        id: format!("clipboard:{id}"),
        title,
        subtitle,
        kind: ItemKind::Clipboard,
        icon_key: "clipboard".to_string(),
        path: None,
        preview_text: Some(content.to_string()),
        badge: pinned.then(|| "Pinned".to_string()),
        autocomplete: None,
        score,
        primary_action: ItemAction::PasteText {
            text: content.to_string(),
        },
        secondary_actions: vec![NamedAction {
            id: format!("clipboard-copy:{id}"),
            label: "Copy".to_string(),
            shortcut_hint: "⌘C".to_string(),
            action: ItemAction::CopyText {
                text: content.to_string(),
            },

            icon_key: None,
        }],

        control: None,
    }
}

#[allow(clippy::too_many_arguments)]
fn image_item(
    id: i64,
    source_app: Option<&str>,
    pinned: bool,
    created_at: i64,
    image_path: &str,
    width: u32,
    height: u32,
    ocr_text: &str,
) -> SearchItem {
    let ocr = ocr_text.trim();
    let resolution = format!("{width}×{height}");
    let title = if ocr.is_empty() {
        format!("Screenshot / Image ({resolution})")
    } else {
        format!("Image · {}", preview_text(ocr))
    };
    let when = format_timestamp(created_at);
    let subtitle = match source_app.map(str::trim).filter(|app| !app.is_empty()) {
        Some(app) => format!("{app} · {resolution} · {when}"),
        None => format!("{resolution} · {when}"),
    };
    let preview_text = if ocr.is_empty() {
        Some(resolution.clone())
    } else {
        Some(format!("{ocr}\n{resolution}"))
    };
    let badge = if pinned {
        Some("Pinned".to_string())
    } else if ocr.is_empty() {
        Some("Image".to_string())
    } else {
        Some("OCR".to_string())
    };
    let score = if pinned {
        created_at.saturating_add(PIN_SCORE_BIAS)
    } else {
        created_at
    };
    let primary_action = if !ocr.is_empty() {
        ItemAction::PasteText {
            text: ocr.to_string(),
        }
    } else if !image_path.is_empty() {
        ItemAction::OpenPath {
            path: image_path.to_string(),
        }
    } else {
        ItemAction::CopyText {
            text: String::new(),
        }
    };
    let mut secondary_actions = Vec::new();
    if !ocr.is_empty() {
        secondary_actions.push(NamedAction {
            id: format!("clipboard-ocr:{id}"),
            label: "Copy OCR Text".to_string(),
            shortcut_hint: "⌘C".to_string(),
            action: ItemAction::CopyText {
                text: ocr.to_string(),
            },

            icon_key: None,
        });
    }
    if !image_path.is_empty() {
        secondary_actions.push(NamedAction {
            id: format!("clipboard-reveal:{id}"),
            label: "Reveal in Finder".to_string(),
            shortcut_hint: "⌘R".to_string(),
            action: ItemAction::RevealInFinder {
                path: image_path.to_string(),
            },

            icon_key: None,
        });
    }
    secondary_actions.push(NamedAction {
        id: format!("clipboard-pin:{id}"),
        label: "Pin".to_string(),
        shortcut_hint: "⌘⇧P".to_string(),
        action: ItemAction::ExecutePlugin {
            plugin_id: "clipboard".to_string(),
            action_id: "toggle-pin".to_string(),
            payload: id.to_string(),
        },

        icon_key: None,
    });
    SearchItem {
        id: format!("clipboard:{id}"),
        title,
        subtitle,
        kind: ItemKind::Clipboard,
        icon_key: "clipboard".to_string(),
        path: (!image_path.is_empty()).then(|| image_path.to_string()),
        preview_text,
        badge,
        autocomplete: None,
        score,
        primary_action,
        secondary_actions,

        control: None,
    }
}

fn format_timestamp(millis: i64) -> String {
    #[cfg(unix)]
    {
        if let Some(formatted) = format_local_timestamp(millis) {
            return formatted;
        }
    }
    format_utc_timestamp(millis)
}

#[cfg(unix)]
fn format_local_timestamp(millis: i64) -> Option<String> {
    #[repr(C)]
    struct Tm {
        tm_sec: i32,
        tm_min: i32,
        tm_hour: i32,
        tm_mday: i32,
        tm_mon: i32,
        tm_year: i32,
        tm_wday: i32,
        tm_yday: i32,
        tm_isdst: i32,
        tm_gmtoff: i64,
        tm_zone: *mut std::ffi::c_char,
    }
    unsafe extern "C" {
        fn localtime_r(clock: *const i64, result: *mut Tm) -> *mut Tm;
    }
    let secs = millis.div_euclid(1000);
    unsafe {
        let mut tm = std::mem::zeroed::<Tm>();
        if localtime_r(&secs, &mut tm).is_null() {
            return None;
        }
        Some(format!(
            "{:04}-{:02}-{:02} {:02}:{:02}",
            tm.tm_year + 1900,
            tm.tm_mon + 1,
            tm.tm_mday,
            tm.tm_hour,
            tm.tm_min
        ))
    }
}

fn format_utc_timestamp(millis: i64) -> String {
    let secs = millis.div_euclid(1000);
    let days = secs.div_euclid(86_400);
    let tod = secs.rem_euclid(86_400) as u32;
    let hour = tod / 3600;
    let minute = (tod % 3600) / 60;
    let (year, month, day) = civil_from_days(days);
    format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02} UTC")
}

fn civil_from_days(days: i64) -> (i32, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let mut year = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = (if mp < 10 { mp + 3 } else { mp - 9 }) as u32;
    if month <= 2 {
        year += 1;
    }
    (year as i32, month, day)
}

fn write_png_atomic(path: &Path, bytes: &[u8]) -> anyhow::Result<()> {
    if let Ok(meta) = std::fs::metadata(path)
        && meta.is_file()
        && meta.len() > 0
    {
        return Ok(());
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).with_context(|| {
            format!(
                "failed to create clipboard image directory {}",
                parent.display()
            )
        })?;
    }
    let tmp_name = format!(
        ".{}.{}.{}.tmp",
        path.file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("image"),
        std::process::id(),
        unix_now_millis()
    );
    let tmp = path.with_file_name(tmp_name);
    let write_result = (|| -> anyhow::Result<()> {
        let mut file = std::fs::File::create(&tmp).with_context(|| {
            format!(
                "failed to create temporary clipboard image {}",
                tmp.display()
            )
        })?;
        file.write_all(bytes).with_context(|| {
            format!(
                "failed to write temporary clipboard image {}",
                tmp.display()
            )
        })?;
        file.sync_all().with_context(|| {
            format!("failed to sync temporary clipboard image {}", tmp.display())
        })?;
        Ok(())
    })();
    if let Err(err) = write_result {
        let _ = std::fs::remove_file(&tmp);
        return Err(err);
    }
    if let Err(err) = std::fs::rename(&tmp, path) {
        let _ = std::fs::remove_file(&tmp);
        if path.is_file() {
            return Ok(());
        }
        return Err(err)
            .with_context(|| format!("failed to publish clipboard image {}", path.display()));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry_id(item: &SearchItem) -> i64 {
        item.id
            .strip_prefix("clipboard:")
            .and_then(|id| id.parse().ok())
            .unwrap_or_else(|| panic!("unexpected clipboard id {}", item.id))
    }

    fn contains_iso_date(text: &str) -> bool {
        let bytes = text.as_bytes();
        bytes.windows(10).any(|window| {
            window[0].is_ascii_digit()
                && window[1].is_ascii_digit()
                && window[2].is_ascii_digit()
                && window[3].is_ascii_digit()
                && window[4] == b'-'
                && window[5].is_ascii_digit()
                && window[6].is_ascii_digit()
                && window[7] == b'-'
                && window[8].is_ascii_digit()
                && window[9].is_ascii_digit()
        })
    }

    #[test]
    fn ignores_blank_and_password_managers_and_dedups_by_hash() -> anyhow::Result<()> {
        let store = ClipboardStore::open_in_memory()?;
        assert!(!store.record("   \n\t", None)?);
        assert!(!store.record("", Some("Notes"))?);
        for app in ClipboardStore::default_excluded_apps() {
            assert!(!store.record("secret", Some(app))?);
            assert!(!store.record("secret", Some(&app.to_ascii_uppercase()))?);
        }
        assert!(!store.record("secret", Some("1Password 7"))?);
        assert!(!store.record("secret", Some("lastpass-helper"))?);
        assert_eq!(store.count()?, 0);

        assert!(store.record("Hello", Some("Notes"))?);
        assert!(store.record("Other", Some("Safari"))?);
        assert!(store.record("Hello", Some("TextEdit"))?);
        assert_eq!(store.count()?, 2);

        let items = store.search("", 10)?;
        assert_eq!(items[0].preview_text.as_deref(), Some("Hello"));
        assert_eq!(items[0].subtitle, "TextEdit");
        assert_eq!(items[1].preview_text.as_deref(), Some("Other"));
        Ok(())
    }

    #[test]
    fn search_is_case_insensitive_and_pins_sort_first() -> anyhow::Result<()> {
        let store = ClipboardStore::open_in_memory()?;
        assert!(store.record("Hello World", None)?);
        assert!(store.record("second line\nmore", Some("Notes"))?);
        let items = store.search("HELLO", 10)?;
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].kind, ItemKind::Clipboard);
        assert_eq!(items[0].icon_key, "clipboard");
        assert_eq!(items[0].preview_text.as_deref(), Some("Hello World"));
        assert_eq!(items[0].title, "Hello World");
        match &items[0].primary_action {
            ItemAction::PasteText { text } => assert_eq!(text, "Hello World"),
            other => panic!("unexpected primary action {other:?}"),
        }
        assert!(matches!(
            &items[0].secondary_actions[0].action,
            ItemAction::CopyText { text } if text == "Hello World"
        ));

        let multiline = store.search("second", 10)?;
        assert_eq!(multiline[0].title, "second line");
        assert_eq!(
            multiline[0].preview_text.as_deref(),
            Some("second line\nmore")
        );

        let older_id = entry_id(&store.search("Hello", 1)?[0]);
        assert!(store.toggle_pin(older_id)?);
        assert!(!store.toggle_pin(older_id)?);
        assert!(store.toggle_pin(older_id)?);
        assert!(store.record("newest", None)?);
        let ordered = store.search("", 10)?;
        assert_eq!(ordered[0].preview_text.as_deref(), Some("Hello World"));
        assert_eq!(ordered[0].badge.as_deref(), Some("Pinned"));
        assert!(ordered[0].score > ordered[1].score);
        store.delete(entry_id(&ordered[1]))?;
        assert_eq!(store.count()?, 2);
        store.delete(entry_id(&ordered[1]))?;
        store.clear()?;
        assert_eq!(store.count()?, 0);
        assert!(store.toggle_pin(42).is_err());
        Ok(())
    }

    #[test]
    fn like_query_treats_wildcards_literally() -> anyhow::Result<()> {
        let store = ClipboardStore::open_in_memory()?;
        assert!(store.record("100%_done", None)?);
        assert!(store.record("100abdone", None)?);
        let items = store.search("100%_d", 10)?;
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].preview_text.as_deref(), Some("100%_done"));
        Ok(())
    }

    #[test]
    fn history_cap_keeps_pinned_and_newest_unpinned() -> anyhow::Result<()> {
        let store = ClipboardStore::open_in_memory()?;
        assert!(store.record("clip-0-end", None)?);
        let pinned_id = entry_id(&store.search("clip-0-end", 1)?[0]);
        assert!(store.toggle_pin(pinned_id)?);
        for index in 1..=1001 {
            assert!(store.record(&format!("clip-{index}-end"), None)?);
        }
        assert_eq!(store.count()?, 1001);
        assert_eq!(store.search("clip-0-end", 5)?.len(), 1);
        assert!(store.search("clip-1-end", 5)?.is_empty());
        assert_eq!(store.search("clip-1001-end", 5)?.len(), 1);
        Ok(())
    }

    #[test]
    fn file_database_uses_wal_and_creates_parents() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("nested").join("clips.sqlite");
        let store = ClipboardStore::open(&path)?;
        assert!(store.record("persisted", Some("Notes"))?);
        let mode: String = store
            .lock()
            .query_row("PRAGMA journal_mode", [], |row| row.get(0))?;
        assert_eq!(mode.to_ascii_lowercase(), "wal");
        drop(store);
        let reopened = ClipboardStore::open(&path)?;
        assert_eq!(reopened.count()?, 1);
        assert_eq!(content_hash("same"), content_hash("same"));
        assert_ne!(content_hash("same"), content_hash("different"));
        Ok(())
    }

    #[test]
    fn sha256_matches_known_vectors() {
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn migrates_legacy_text_database_without_losing_rows() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("legacy.sqlite");
        {
            let conn = rusqlite::Connection::open(&path)?;
            conn.execute_batch(
                "CREATE TABLE clipboard_entries (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    content TEXT NOT NULL,
                    content_hash TEXT NOT NULL UNIQUE,
                    preview TEXT NOT NULL,
                    source_app TEXT,
                    pinned INTEGER NOT NULL DEFAULT 0,
                    created_at INTEGER NOT NULL
                );",
            )?;
            conn.execute(
                "INSERT INTO clipboard_entries
                    (content, content_hash, preview, source_app, pinned, created_at)
                 VALUES ('legacy clipboard text', 'legacyhash', 'legacy clipboard text', 'TextEdit', 0, 10)",
                [],
            )?;
        }
        let store = ClipboardStore::open(&path)?;
        assert_eq!(store.count()?, 1);
        let mut names = Vec::new();
        {
            let conn = store.lock();
            let mut stmt = conn.prepare("PRAGMA table_info(clipboard_entries)")?;
            let rows = stmt.query_map([], |row| row.get::<_, String>(1))?;
            for row in rows {
                names.push(row?);
            }
        }
        for required in [
            "entry_kind",
            "image_path",
            "image_width",
            "image_height",
            "ocr_text",
        ] {
            assert!(
                names.iter().any(|name| name == required),
                "missing {required} in {names:?}"
            );
        }
        let items = store.search("legacy", 5)?;
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].path, None);
        assert_eq!(
            items[0].preview_text.as_deref(),
            Some("legacy clipboard text")
        );
        match &items[0].primary_action {
            ItemAction::PasteText { text } => assert_eq!(text, "legacy clipboard text"),
            other => panic!("unexpected primary action {other:?}"),
        }
        assert!(store.record("fresh text", Some("Notes"))?);
        drop(store);
        let reopened = ClipboardStore::open(&path)?;
        assert_eq!(reopened.count()?, 2);
        assert_eq!(reopened.search("fresh text", 5)?.len(), 1);
        Ok(())
    }

    #[test]
    fn record_image_dedups_filters_password_managers_and_searches_ocr() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let db = dir.path().join("clips.sqlite");
        let store = ClipboardStore::open(&db)?;
        let secret = b"secret-image-bytes";
        assert!(store.record_image(b"", 1, 1, None, None)?.is_none());
        for app in ClipboardStore::default_excluded_apps() {
            assert!(store.record_image(secret, 2, 2, Some(app), None)?.is_none());
        }
        assert!(
            store
                .record_image(secret, 2, 2, Some("1Password 7"), None)?
                .is_none()
        );
        assert_eq!(store.count()?, 0);
        assert!(!store.image_dir.exists() || std::fs::read_dir(&store.image_dir)?.next().is_none());

        let bytes = b"clipboard-png-payload-v1";
        let id = store
            .record_image(bytes, 32, 16, Some("Preview"), None)?
            .expect("stored image");
        let png = store.image_dir.join(format!("{}.png", sha256_hex(bytes)));
        assert_eq!(std::fs::read(&png)?, bytes);
        assert_eq!(store.count()?, 1);
        let first = &store.search("", 5)?[0];
        assert_eq!(first.title, "Screenshot / Image (32×16)");
        assert_eq!(first.badge.as_deref(), Some("Image"));
        assert_eq!(first.path.as_deref(), Some(png.to_str().unwrap()));
        assert!(first.subtitle.contains("Preview"));
        assert!(first.subtitle.contains("32×16"));
        assert!(
            contains_iso_date(&first.subtitle),
            "subtitle missing YYYY-MM-DD: {}",
            first.subtitle
        );
        assert!(matches!(
            first.primary_action,
            ItemAction::OpenPath { ref path } if path == png.to_str().unwrap()
        ));
        let labels: Vec<_> = first
            .secondary_actions
            .iter()
            .map(|action| action.label.as_str())
            .collect();
        assert!(labels.contains(&"Reveal in Finder"));
        assert!(labels.contains(&"Pin"));
        assert!(!labels.contains(&"Copy OCR Text"));

        let past =
            std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000);
        std::fs::File::options()
            .write(true)
            .open(&png)?
            .set_modified(past)?;
        let again = store
            .record_image(bytes, 32, 16, Some("Safari"), Some("   "))?
            .expect("deduped image");
        assert_eq!(again, id);
        assert_eq!(store.count()?, 1);
        assert_eq!(
            std::fs::read_dir(&store.image_dir)?.count(),
            1,
            "duplicate image rewrote or duplicated the png"
        );
        let modified = std::fs::metadata(&png)?.modified()?;
        let delta = modified
            .duration_since(past)
            .unwrap_or_else(|err| err.duration());
        assert!(
            delta < std::time::Duration::from_secs(2),
            "duplicate image rewrote the png"
        );
        assert!(store.search("", 1)?[0].subtitle.contains("Safari"));

        assert!(store.search("报错", 5)?.is_empty());
        store.update_ocr_text(id, "构建报错：缺少符号\n第二行")?;
        let hits = store.search("报错", 5)?;
        assert_eq!(hits.len(), 1);
        assert!(hits[0].title.starts_with("Image · 构建报错"));
        assert_eq!(hits[0].badge.as_deref(), Some("OCR"));
        assert_eq!(hits[0].path.as_deref(), Some(png.to_str().unwrap()));
        let preview = hits[0].preview_text.as_deref().unwrap();
        assert!(preview.contains("构建报错：缺少符号"));
        assert!(preview.contains("第二行"));
        assert!(preview.contains("32×16"));
        match &hits[0].primary_action {
            ItemAction::PasteText { text } => {
                assert!(text.contains("构建报错：缺少符号"));
                assert!(text.contains("第二行"));
            }
            other => panic!("unexpected primary action {other:?}"),
        }
        let labels: Vec<_> = hits[0]
            .secondary_actions
            .iter()
            .map(|action| action.label.as_str())
            .collect();
        assert_eq!(labels, vec!["Copy OCR Text", "Reveal in Finder", "Pin"]);
        assert!(matches!(
            &hits[0].secondary_actions[0].action,
            ItemAction::CopyText { text } if text.contains("报错")
        ));
        assert!(matches!(
            &hits[0].secondary_actions[1].action,
            ItemAction::RevealInFinder { path } if path == png.to_str().unwrap()
        ));
        assert!(store.search("Safari", 5)?.len() == 1);
        assert!(store.toggle_pin(id)?);
        assert_eq!(store.search("报错", 1)?[0].badge.as_deref(), Some("Pinned"));
        assert!(store.update_ocr_text(999_999, "nope").is_err());

        assert!(store.record("plain text clip", Some("Notes"))?);
        let text_hits = store.search("plain text", 5)?;
        assert_eq!(text_hits.len(), 1);
        assert_eq!(text_hits[0].path, None);
        assert!(matches!(
            text_hits[0].primary_action,
            ItemAction::PasteText { ref text } if text == "plain text clip"
        ));

        store.delete(id)?;
        assert!(!png.exists());
        assert!(
            store
                .record_image(b"another-image", 4, 4, None, Some("备忘"))?
                .is_some()
        );
        store.clear()?;
        assert_eq!(store.count()?, 0);
        assert!(!store.image_dir.exists() || std::fs::read_dir(&store.image_dir)?.next().is_none());
        Ok(())
    }

    #[test]
    fn image_prune_deletes_unreferenced_png_files() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let store = ClipboardStore::open(&dir.path().join("clips.sqlite"))?;
        let bytes = |index: u32| format!("image-bytes-{index:05}").into_bytes();
        let path_for = |index: u32| {
            store
                .image_dir
                .join(format!("{}.png", sha256_hex(&bytes(index))))
        };
        let pinned = store
            .record_image(&bytes(0), 1, 1, Some("PinnedApp"), None)?
            .expect("pinned image");
        assert!(store.toggle_pin(pinned)?);
        for index in 1..=1001 {
            assert!(
                store
                    .record_image(&bytes(index), 1, 1, None, None)?
                    .is_some()
            );
        }
        assert_eq!(store.count()?, 1001);
        assert!(path_for(0).is_file(), "pinned png was deleted");
        assert!(!path_for(1).exists(), "pruned png leaked on disk");
        assert!(path_for(2).is_file());
        assert!(path_for(1001).is_file());
        assert_eq!(store.search("", 1)?[0].id, format!("clipboard:{pinned}"));
        Ok(())
    }
}
