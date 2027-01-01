use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use anyhow::Context;
use rusqlite::OpenFlags;
use rusqlite::types::ValueRef;

use crate::scope::Intent;
use crate::types::FsScope;

static SNAPSHOT_SEQ: AtomicU64 = AtomicU64::new(1);

pub(crate) struct SqliteSnapshot {
    path: PathBuf,
}

impl Drop for SqliteSnapshot {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
        let _ = std::fs::remove_file(suffix_path(&self.path, "-wal"));
        let _ = std::fs::remove_file(suffix_path(&self.path, "-shm"));
    }
}

pub fn fs_sqlite_query(
    scope: &FsScope,
    db_path: impl AsRef<Path>,
    sql: &str,
    params: &[String],
    max_rows: usize,
) -> anyhow::Result<Vec<Vec<String>>> {
    let sql = normalize_select(sql)?;
    let access = scope.authorize(db_path.as_ref(), Intent::Read)?;
    let meta = std::fs::metadata(&access.path)
        .with_context(|| format!("stat {}", access.path.display()))?;
    if !meta.is_file() {
        anyhow::bail!("sqlite path is not a file");
    }
    let snapshot = copy_sqlite_snapshot(&access.path)?;
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY
        | OpenFlags::SQLITE_OPEN_URI
        | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let connection = rusqlite::Connection::open_with_flags(sqlite_ro_uri(&snapshot.path), flags)
        .with_context(|| format!("open snapshot {}", snapshot.path.display()))?;
    connection.pragma_update(None, "query_only", true)?;
    let mut statement = connection.prepare(&sql)?;
    if !statement.readonly() {
        anyhow::bail!("only read-only SELECT statements are allowed");
    }
    let width = statement.column_count();
    let mut rows = statement.query(rusqlite::params_from_iter(params.iter()))?;
    let mut out = Vec::new();
    while out.len() < max_rows {
        let Some(row) = rows.next()? else {
            break;
        };
        let mut record = Vec::with_capacity(width);
        for index in 0..width {
            record.push(cell_string(row.get_ref(index)?)?);
        }
        out.push(record);
    }
    Ok(out)
}

pub(crate) fn copy_sqlite_snapshot(path: &Path) -> anyhow::Result<SqliteSnapshot> {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    let seq = SNAPSHOT_SEQ.fetch_add(1, Ordering::Relaxed);
    let dest = std::env::temp_dir().join(format!(
        "spark-cap-fs-{}-{nanos}-{seq}.sqlite",
        std::process::id()
    ));
    std::fs::copy(path, &dest).with_context(|| format!("copy {}", path.display()))?;
    for extra in ["-wal", "-shm"] {
        let source = suffix_path(path, extra);
        if source.is_file() {
            std::fs::copy(&source, suffix_path(&dest, extra))
                .with_context(|| format!("copy {}", source.display()))?;
        }
    }
    Ok(SqliteSnapshot { path: dest })
}

fn normalize_select(sql: &str) -> anyhow::Result<String> {
    if sql.as_bytes().contains(&0) {
        anyhow::bail!("sql contains a NUL byte");
    }
    let trimmed = sql.trim();
    let trimmed = trimmed.strip_suffix(';').unwrap_or(trimmed).trim();
    if trimmed.is_empty() {
        anyhow::bail!("sql is empty");
    }
    if trimmed.contains(';') {
        anyhow::bail!("multiple SQL statements are not allowed");
    }
    let head = trimmed.split_whitespace().next().unwrap_or("");
    if !head.eq_ignore_ascii_case("select") && !head.eq_ignore_ascii_case("with") {
        anyhow::bail!("only SELECT statements are allowed");
    }
    Ok(trimmed.to_owned())
}

fn cell_string(value: ValueRef<'_>) -> anyhow::Result<String> {
    Ok(match value {
        ValueRef::Null => String::new(),
        ValueRef::Integer(value) => value.to_string(),
        ValueRef::Real(value) => value.to_string(),
        ValueRef::Text(value) => String::from_utf8_lossy(value).into_owned(),
        ValueRef::Blob(value) => format!("blob:{}", value.len()),
    })
}

fn sqlite_ro_uri(path: &Path) -> String {
    match url::Url::from_file_path(path) {
        Ok(mut file_url) => {
            file_url.set_query(Some("mode=ro"));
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
        let snapshot = copy_sqlite_snapshot(&source).unwrap();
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
