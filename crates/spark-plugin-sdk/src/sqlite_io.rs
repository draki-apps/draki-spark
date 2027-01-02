//! Read-only SQLite snapshots that avoid fighting a live browser lock.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use anyhow::Context;

use crate::util::shorten_path;

static SNAPSHOT_SEQ: AtomicU64 = AtomicU64::new(0);
const DEFAULT_PREFIX: &str = "spark-sqlite";
const MAX_PREFIX_BYTES: usize = 48;

#[derive(Debug)]
pub struct SqliteSnapshot {
    pub path: PathBuf,
}

impl Drop for SqliteSnapshot {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
        let _ = std::fs::remove_file(suffix_path(&self.path, "-wal"));
        let _ = std::fs::remove_file(suffix_path(&self.path, "-shm"));
    }
}

pub fn with_sqlite_readonly<T>(
    path: &Path,
    prefix: &str,
    read: impl Fn(&rusqlite::Connection) -> anyhow::Result<T>,
) -> anyhow::Result<T> {
    if path.as_os_str().is_empty() {
        anyhow::bail!("sqlite database path must not be empty");
    }
    let has_wal = has_nonempty_wal(path);
    if let Some(uri) = sqlite_ro_uri(path, !has_wal) {
        let uri_flags = rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY
            | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX
            | rusqlite::OpenFlags::SQLITE_OPEN_URI;
        if let Ok(connection) = rusqlite::Connection::open_with_flags(&uri, uri_flags) {
            let _ = connection.busy_timeout(std::time::Duration::ZERO);
            if let Ok(value) = read(&connection) {
                return Ok(value);
            }
        }
    }

    let snapshot = copy_sqlite_database(path, prefix)?;
    let ro_flags =
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX;
    if (!has_nonempty_wal(&snapshot.path) || suffix_path(&snapshot.path, "-shm").is_file())
        && let Ok(connection) = rusqlite::Connection::open_with_flags(&snapshot.path, ro_flags)
        && let Ok(value) = read(&connection)
    {
        return Ok(value);
    }

    // When a live WAL file was copied without a matching `-shm` index, SQLite needs write
    // permission on our private temp snapshot to reconstruct the WAL index in temp_dir;
    // `query_only = ON` keeps every statement strictly read-only.
    let recovery_flags =
        rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let connection = rusqlite::Connection::open_with_flags(&snapshot.path, recovery_flags)
        .or_else(|_| rusqlite::Connection::open_with_flags(&snapshot.path, ro_flags))
        .with_context(|| format!("open snapshot {}", shorten_path(&snapshot.path)))?;
    let _ = connection.pragma_update(None, "query_only", true);
    read(&connection)
}

pub fn copy_sqlite_database(path: &Path, prefix: &str) -> anyhow::Result<SqliteSnapshot> {
    if path.as_os_str().is_empty() {
        anyhow::bail!("sqlite database path must not be empty");
    }
    let clean_prefix = sanitize_prefix(prefix);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    let seq = SNAPSHOT_SEQ.fetch_add(1, Ordering::Relaxed);
    let dest = std::env::temp_dir().join(format!(
        "{clean_prefix}-{}-{nanos}-{seq}.sqlite",
        std::process::id()
    ));
    std::fs::copy(path, &dest).with_context(|| format!("copy {}", shorten_path(path)))?;
    // Wrap in `SqliteSnapshot` immediately so partial sidecar failures still clean up on drop.
    let snapshot = SqliteSnapshot { path: dest };
    for extra in ["-wal", "-shm"] {
        let source = suffix_path(path, extra);
        if source.is_file() {
            let _ = std::fs::copy(source, suffix_path(&snapshot.path, extra));
        }
    }
    Ok(snapshot)
}

fn sanitize_prefix(prefix: &str) -> String {
    let mut out = String::with_capacity(prefix.len().min(MAX_PREFIX_BYTES));
    for ch in prefix.trim().chars() {
        if out.len() >= MAX_PREFIX_BYTES {
            break;
        }
        if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' {
            out.push(ch);
        } else {
            out.push('_');
        }
    }
    let trimmed = out.trim_matches(|ch| ch == '-' || ch == '_');
    if trimmed.is_empty() {
        DEFAULT_PREFIX.to_owned()
    } else if trimmed.len() == out.len() {
        out
    } else {
        trimmed.to_owned()
    }
}

fn has_nonempty_wal(path: &Path) -> bool {
    std::fs::metadata(suffix_path(path, "-wal"))
        .map(|meta| meta.is_file() && meta.len() > 0)
        .unwrap_or(false)
}

fn sqlite_ro_uri(path: &Path, immutable: bool) -> Option<String> {
    let resolved = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::path::absolute(path).ok()?
    };
    let mut file_url = url::Url::from_file_path(&resolved).ok()?;
    let query = if immutable {
        "mode=ro&immutable=1"
    } else {
        "mode=ro"
    };
    file_url.set_query(Some(query));
    Some(file_url.into())
}

fn suffix_path(path: &Path, suffix: &str) -> PathBuf {
    let mut owned = path.as_os_str().to_os_string();
    owned.push(suffix);
    PathBuf::from(owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snapshot_removes_main_wal_and_shm() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("places.sqlite");
        std::fs::write(&source, b"not really sqlite").unwrap();
        std::fs::write(suffix_path(&source, "-wal"), b"wal").unwrap();
        std::fs::write(suffix_path(&source, "-shm"), b"shm").unwrap();
        let snapshot = copy_sqlite_database(&source, "spark-sqlite-test").unwrap();
        let copied = snapshot.path.clone();
        assert!(copied.is_file());
        assert!(suffix_path(&copied, "-wal").is_file());
        assert!(suffix_path(&copied, "-shm").is_file());
        drop(snapshot);
        assert!(!copied.exists());
        assert!(!suffix_path(&copied, "-wal").exists());
        assert!(!suffix_path(&copied, "-shm").exists());
    }

    #[test]
    fn sanitize_prefix_blocks_path_separators_and_oversized_names() {
        assert_eq!(sanitize_prefix(""), DEFAULT_PREFIX);
        assert_eq!(sanitize_prefix("   ---___   "), DEFAULT_PREFIX);
        assert_eq!(
            sanitize_prefix("../../browser/history:chrome"),
            "browser_history_chrome"
        );
        let long = "a".repeat(200);
        assert_eq!(sanitize_prefix(&long).len(), MAX_PREFIX_BYTES);
    }

    #[test]
    fn empty_path_is_rejected_cleanly() {
        assert!(copy_sqlite_database(Path::new(""), "test").is_err());
        let res = with_sqlite_readonly(Path::new(""), "test", |_| Ok(()));
        assert!(res.is_err());
    }

    #[test]
    fn readonly_reads_uncheckpointed_wal_rows_and_forbids_mutation() {
        let dir = tempfile::tempdir().unwrap();
        let db_path = dir.path().join("history.sqlite");
        let writer = rusqlite::Connection::open(&db_path).unwrap();
        writer.pragma_update(None, "journal_mode", "WAL").unwrap();
        writer.pragma_update(None, "wal_autocheckpoint", 0).unwrap();
        writer
            .execute("CREATE TABLE entries (title TEXT NOT NULL)", [])
            .unwrap();
        writer
            .execute(
                "INSERT INTO entries (title) VALUES ('bookmark-entry-你好🚀')",
                [],
            )
            .unwrap();
        assert!(has_nonempty_wal(&db_path));

        let rows = with_sqlite_readonly(&db_path, "../wal/test", |conn| {
            let mut stmt = conn.prepare("SELECT title FROM entries")?;
            let items = stmt
                .query_map([], |row| row.get::<_, String>(0))?
                .collect::<Result<Vec<_>, _>>()?;
            Ok(items)
        })
        .unwrap();
        assert_eq!(rows, vec!["bookmark-entry-你好🚀"]);

        // Simulate a snapshot where `-shm` is absent while `-wal` holds uncheckpointed rows.
        let orphan_dir = tempfile::tempdir().unwrap();
        let orphan_db = orphan_dir.path().join("orphan.sqlite");
        std::fs::copy(&db_path, &orphan_db).unwrap();
        std::fs::copy(
            suffix_path(&db_path, "-wal"),
            suffix_path(&orphan_db, "-wal"),
        )
        .unwrap();
        drop(writer);

        let recovered = with_sqlite_readonly(&orphan_db, "orphan", |conn| {
            assert!(
                conn.execute("INSERT INTO entries (title) VALUES ('blocked')", [])
                    .is_err(),
                "readonly connection must reject writes"
            );
            let count: i64 = conn.query_row("SELECT COUNT(*) FROM entries", [], |r| r.get(0))?;
            Ok(count)
        })
        .unwrap();
        assert_eq!(recovered, 1);
    }
}
