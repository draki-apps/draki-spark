//! Low-level WAL SQLite connection opening, sidecar symlink rejection, and corrupt-DB recovery.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::Context;
use rusqlite::{Connection, ErrorCode};

use super::io::{backup_corrupt_file, parent_is_symlink};

/// Default SQLite busy timeout (5,000 ms) preventing transient `SQLITE_BUSY` failures.
pub const DEFAULT_SQLITE_BUSY_TIMEOUT_MS: u64 = 5_000;

const SIDECAR_SUFFIXES: [&str; 3] = ["-wal", "-shm", "-journal"];

/// Validates that `path`, its parent directory, and `-wal`/`-shm`/`-journal` sidecars are not symlinks.
pub fn validate_sqlite_db_path(path: &Path) -> anyhow::Result<()> {
    if path.as_os_str().is_empty() || path.file_name().is_none() {
        anyhow::bail!("SQLite path `{}` is invalid", path.display());
    }
    if parent_is_symlink(path) {
        anyhow::bail!(
            "refusing to open SQLite database inside symlinked directory `{}`",
            path.display()
        );
    }
    reject_symlink_or_dir(path)?;
    for sidecar in sidecar_paths(path) {
        reject_symlink_or_dir(&sidecar)?;
    }
    Ok(())
}

/// Opens a WAL-mode SQLite connection with symlink checks, `busy_timeout`, and corrupt-DB recovery.
pub fn open_wal_sqlite(path: &Path, busy_timeout_ms: u64) -> anyhow::Result<Connection> {
    validate_sqlite_db_path(path)?;
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)
            .with_context(|| format!("create SQLite directory {}", parent.display()))?;
        validate_sqlite_db_path(path)?;
    }
    match try_open_and_verify(path, busy_timeout_ms) {
        Ok(conn) => Ok(conn),
        Err(err) if is_sqlite_corruption_anyhow(&err) => {
            quarantine_corrupt_sqlite(path)?;
            open_wal_sqlite_fresh(path, busy_timeout_ms)
        }
        Err(err) => Err(err),
    }
}

pub(super) fn open_wal_sqlite_fresh(
    path: &Path,
    busy_timeout_ms: u64,
) -> anyhow::Result<Connection> {
    validate_sqlite_db_path(path)?;
    try_open_and_verify(path, busy_timeout_ms)
}

fn try_open_and_verify(path: &Path, busy_timeout_ms: u64) -> anyhow::Result<Connection> {
    let conn = Connection::open(path).with_context(|| format!("open SQLite {}", path.display()))?;
    tighten_unix_permissions(path);
    configure_pragmas(&conn, true, busy_timeout_ms)?;
    let status: String = conn
        .query_row("PRAGMA quick_check(1);", [], |row| row.get(0))
        .context("run SQLite quick_check")?;
    if !status.eq_ignore_ascii_case("ok") {
        anyhow::bail!(
            "SQLite database `{}` failed quick_check: {status}",
            path.display()
        );
    }
    Ok(conn)
}

pub(super) fn configure_pragmas(
    conn: &Connection,
    wal: bool,
    busy_timeout_ms: u64,
) -> anyhow::Result<()> {
    let timeout = busy_timeout_ms.max(250);
    conn.busy_timeout(Duration::from_millis(timeout))
        .context("set SQLite busy_timeout")?;
    if wal {
        let mode: String = conn
            .query_row("PRAGMA journal_mode = WAL;", [], |row| row.get(0))
            .context("enable SQLite WAL journal_mode")?;
        if !mode.eq_ignore_ascii_case("wal") && !mode.eq_ignore_ascii_case("memory") {
            anyhow::bail!("SQLite refused WAL journal_mode (got `{mode}`)");
        }
    }
    conn.execute_batch(
        "PRAGMA synchronous = NORMAL;
         PRAGMA foreign_keys = ON;
         PRAGMA temp_store = MEMORY;",
    )
    .context("configure SQLite safety pragmas")
}

pub(super) fn quarantine_corrupt_sqlite(path: &Path) -> anyhow::Result<()> {
    validate_sqlite_db_path(path)?;
    if path.exists() {
        let raw = fs::read(path).ok();
        backup_corrupt_file(path, raw.as_deref());
        let _ = fs::remove_file(path);
    }
    for sidecar in sidecar_paths(path) {
        let _ = fs::remove_file(sidecar);
    }
    Ok(())
}

fn sidecar_paths(path: &Path) -> [PathBuf; 3] {
    SIDECAR_SUFFIXES.map(|suffix| {
        let mut os = path.as_os_str().to_os_string();
        os.push(suffix);
        PathBuf::from(os)
    })
}

fn reject_symlink_or_dir(path: &Path) -> anyhow::Result<()> {
    if let Ok(meta) = fs::symlink_metadata(path) {
        if meta.file_type().is_symlink() {
            anyhow::bail!("refusing to use symlinked SQLite file `{}`", path.display());
        }
        if meta.file_type().is_dir() {
            anyhow::bail!("SQLite file path `{}` is a directory", path.display());
        }
    }
    Ok(())
}

pub(super) fn is_sqlite_corruption_anyhow(err: &anyhow::Error) -> bool {
    for cause in err.chain() {
        if let Some(rusqlite::Error::SqliteFailure(inner, _)) =
            cause.downcast_ref::<rusqlite::Error>()
            && matches!(
                inner.code,
                ErrorCode::DatabaseCorrupt | ErrorCode::NotADatabase
            )
        {
            return true;
        }
    }
    let msg = err.to_string().to_ascii_lowercase();
    msg.contains("failed quick_check")
        || msg.contains("not a database")
        || msg.contains("database disk image is malformed")
}

fn tighten_unix_permissions(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(meta) = fs::symlink_metadata(path)
            && meta.file_type().is_file()
        {
            let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o600));
        }
    }
    #[cfg(not(unix))]
    let _ = path;
}
