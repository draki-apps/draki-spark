use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use anyhow::Context;
use rusqlite::OpenFlags;
use rusqlite::types::ValueRef;

use crate::scope::Intent;
use crate::types::FsScope;

/// Hard ceiling (64 MiB) across a SQLite snapshot (`.sqlite` + `-wal` + `-shm`).
pub const MAX_SQLITE_SNAPSHOT_BYTES: u64 = 64 * 1024 * 1024;
const SQLITE_QUERY_TIMEOUT: Duration = Duration::from_millis(1_000);
const PROGRESS_HANDLER_OPS: i32 = 1_024;

static SNAPSHOT_SEQ: AtomicU64 = AtomicU64::new(1);

pub(crate) struct SqliteSnapshot {
    dir: PathBuf,
    path: PathBuf,
}

impl Drop for SqliteSnapshot {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
        let _ = std::fs::remove_file(suffix_path(&self.path, "-wal"));
        let _ = std::fs::remove_file(suffix_path(&self.path, "-shm"));
        let _ = std::fs::remove_dir(&self.dir);
    }
}

pub fn fs_sqlite_query(
    scope: &FsScope,
    db_path: impl AsRef<Path>,
    sql: &str,
    params: &[String],
    max_rows: usize,
) -> anyhow::Result<Vec<Vec<String>>> {
    fs_sqlite_query_with_timeout(scope, db_path, sql, params, max_rows, SQLITE_QUERY_TIMEOUT)
}

pub(crate) fn fs_sqlite_query_with_timeout(
    scope: &FsScope,
    db_path: impl AsRef<Path>,
    sql: &str,
    params: &[String],
    max_rows: usize,
    timeout: Duration,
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
    let started = Instant::now();
    connection.progress_handler(
        PROGRESS_HANDLER_OPS,
        Some(move || started.elapsed() >= timeout),
    );
    let mut statement = connection.prepare(&sql)?;
    if !statement.readonly() {
        anyhow::bail!("only read-only SELECT statements are allowed");
    }
    let width = statement.column_count();
    let mut rows = statement.query(rusqlite::params_from_iter(params.iter()))?;
    let mut out = Vec::new();
    while out.len() < max_rows {
        let Some(row) = rows.next().map_err(|err| map_sqlite_error(err, timeout))? else {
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

fn map_sqlite_error(err: rusqlite::Error, timeout: Duration) -> anyhow::Error {
    if matches!(
        err,
        rusqlite::Error::SqliteFailure(
            rusqlite::ffi::Error {
                code: rusqlite::ErrorCode::OperationInterrupted,
                ..
            },
            _
        )
    ) {
        return anyhow::anyhow!("sqlite query timed out after {}ms", timeout.as_millis());
    }
    err.into()
}

pub(crate) fn copy_sqlite_snapshot(path: &Path) -> anyhow::Result<SqliteSnapshot> {
    check_snapshot_budget(path)?;
    let dir = create_private_snapshot_dir()?;
    let dest = dir.join("snapshot.sqlite");
    let snapshot = SqliteSnapshot {
        dir,
        path: dest.clone(),
    };
    let mut remaining = MAX_SQLITE_SNAPSHOT_BYTES;
    copy_capped_0600(path, &dest, &mut remaining)?;
    for extra in ["-wal", "-shm"] {
        let source = suffix_path(path, extra);
        if source.is_file() {
            copy_capped_0600(&source, &suffix_path(&dest, extra), &mut remaining)?;
        }
    }
    Ok(snapshot)
}

fn check_snapshot_budget(path: &Path) -> anyhow::Result<()> {
    let mut total = std::fs::metadata(path)
        .with_context(|| format!("stat {}", path.display()))?
        .len();
    for extra in ["-wal", "-shm"] {
        let sidecar = suffix_path(path, extra);
        if let Ok(meta) = std::fs::metadata(&sidecar)
            && meta.is_file()
        {
            total = total.saturating_add(meta.len());
        }
    }
    if total > MAX_SQLITE_SNAPSHOT_BYTES {
        anyhow::bail!("sqlite database exceeds {MAX_SQLITE_SNAPSHOT_BYTES} byte snapshot cap");
    }
    Ok(())
}

fn create_private_snapshot_dir() -> anyhow::Result<PathBuf> {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    let seq = SNAPSHOT_SEQ.fetch_add(1, Ordering::Relaxed);
    let dir =
        std::env::temp_dir().join(format!("spark-cap-fs-{}-{nanos}-{seq}", std::process::id()));
    #[cfg(unix)]
    let builder = {
        use std::os::unix::fs::DirBuilderExt;
        let mut builder = std::fs::DirBuilder::new();
        builder.mode(0o700);
        builder
    };
    #[cfg(not(unix))]
    let builder = std::fs::DirBuilder::new();
    builder
        .create(&dir)
        .with_context(|| format!("create snapshot dir {}", dir.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700))
            .with_context(|| format!("chmod snapshot dir {}", dir.display()))?;
    }
    Ok(dir)
}

fn copy_capped_0600(source: &Path, dest: &Path, remaining: &mut u64) -> anyhow::Result<()> {
    let src = std::fs::File::open(source).with_context(|| format!("open {}", source.display()))?;
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
        let nofollow = crate::io::unix_o_nofollow();
        if nofollow != 0 {
            options.custom_flags(nofollow);
        }
    }
    let mut dst = options
        .open(dest)
        .with_context(|| format!("create snapshot {}", dest.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        dst.set_permissions(std::fs::Permissions::from_mode(0o600))?;
    }
    let limit = remaining.saturating_add(1);
    let mut limited = src.take(limit);
    let copied = std::io::copy(&mut limited, &mut dst)
        .with_context(|| format!("copy {}", source.display()))?;
    if copied > *remaining {
        anyhow::bail!("sqlite database exceeds {MAX_SQLITE_SNAPSHOT_BYTES} byte snapshot cap");
    }
    *remaining -= copied;
    Ok(())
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
    fn snapshot_uses_private_0700_dir_0600_files_and_cleans_up() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("places.sqlite");
        std::fs::write(&source, b"not really sqlite").unwrap();
        std::fs::write(suffix_path(&source, "-wal"), b"wal").unwrap();
        std::fs::write(suffix_path(&source, "-shm"), b"shm").unwrap();
        let snapshot = copy_sqlite_snapshot(&source).unwrap();
        let snap_dir = snapshot.dir.clone();
        let copied = snapshot.path.clone();
        assert!(copied.is_file());
        assert!(suffix_path(&copied, "-wal").is_file());
        assert!(suffix_path(&copied, "-shm").is_file());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let dir_mode = std::fs::metadata(&snap_dir).unwrap().permissions().mode() & 0o777;
            assert_eq!(dir_mode, 0o700);
            for file in [
                copied.clone(),
                suffix_path(&copied, "-wal"),
                suffix_path(&copied, "-shm"),
            ] {
                let mode = std::fs::metadata(&file).unwrap().permissions().mode() & 0o777;
                assert_eq!(mode, 0o600);
            }
        }
        drop(snapshot);
        assert!(!copied.exists());
        assert!(!suffix_path(&copied, "-wal").exists());
        assert!(!suffix_path(&copied, "-shm").exists());
        assert!(!snap_dir.exists());
    }
}
