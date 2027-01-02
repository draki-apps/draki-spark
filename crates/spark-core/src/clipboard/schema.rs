use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Mutex;

use anyhow::Context;
use rusqlite::Connection;

use super::ClipboardStore;
use super::history::load_runtime_meta;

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

pub(super) fn initialize(
    conn: Connection,
    wal: bool,
    image_dir: PathBuf,
    ephemeral_images: bool,
) -> anyhow::Result<ClipboardStore> {
    conn.busy_timeout(std::time::Duration::from_secs(2))
        .context("failed to set clipboard busy timeout")?;
    // Bound SQLite page cache to 2 MiB and keep transient sort/index scratch in memory.
    conn.pragma_update(None, "cache_size", -2048_i64)
        .context("failed to bound clipboard SQLite page cache")?;
    conn.pragma_update(None, "temp_store", "MEMORY")
        .context("failed to configure clipboard SQLite temp_store")?;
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
    conn.execute_batch(
        "CREATE INDEX IF NOT EXISTS idx_clipboard_entries_image_path
            ON clipboard_entries (image_path)
            WHERE image_path IS NOT NULL AND image_path != '';",
    )
    .context("failed to create clipboard image path index")?;
    let runtime_meta = load_runtime_meta(&conn)?;
    Ok(ClipboardStore {
        conn: Mutex::new(conn),
        runtime_meta: Mutex::new(runtime_meta),
        image_dir,
        ephemeral_images,
    })
}
