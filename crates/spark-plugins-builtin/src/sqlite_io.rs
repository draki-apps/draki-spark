//! Read-only SQLite snapshots that avoid fighting a live browser lock.

use std::path::{Path, PathBuf};

use anyhow::Context;

pub(crate) struct SqliteSnapshot {
    pub path: PathBuf,
}

impl Drop for SqliteSnapshot {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
        let _ = std::fs::remove_file(suffix_path(&self.path, "-wal"));
        let _ = std::fs::remove_file(suffix_path(&self.path, "-shm"));
    }
}

pub(crate) fn with_sqlite_readonly<T>(
    path: &Path,
    prefix: &str,
    read: impl Fn(&rusqlite::Connection) -> anyhow::Result<T>,
) -> anyhow::Result<T> {
    let uri = sqlite_ro_uri(path);
    let uri_flags = rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY
        | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX
        | rusqlite::OpenFlags::SQLITE_OPEN_URI;
    if let Ok(connection) = rusqlite::Connection::open_with_flags(&uri, uri_flags)
        && let Ok(value) = read(&connection)
    {
        return Ok(value);
    }
    let snapshot = copy_sqlite_database(path, prefix)?;
    let flags =
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let connection = rusqlite::Connection::open_with_flags(&snapshot.path, flags)
        .with_context(|| format!("open snapshot {}", snapshot.path.display()))?;
    read(&connection)
}

pub(crate) fn copy_sqlite_database(path: &Path, prefix: &str) -> anyhow::Result<SqliteSnapshot> {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    let dest = std::env::temp_dir().join(format!("{prefix}-{}-{nanos}.sqlite", std::process::id()));
    std::fs::copy(path, &dest).with_context(|| format!("copy {}", path.display()))?;
    for extra in ["-wal", "-shm"] {
        let source = suffix_path(path, extra);
        if source.is_file() {
            let _ = std::fs::copy(source, suffix_path(&dest, extra));
        }
    }
    Ok(SqliteSnapshot { path: dest })
}

fn sqlite_ro_uri(path: &Path) -> String {
    match url::Url::from_file_path(path) {
        Ok(mut file_url) => {
            file_url.set_query(Some("mode=ro&immutable=1"));
            file_url.to_string()
        }
        Err(_) => path.display().to_string(),
    }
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
}
