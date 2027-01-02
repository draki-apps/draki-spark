//! Safe read-only SQLite snapshot reader for live browser databases.
//!
//! Never opens or locks a live browser SQLite file directly: verifies magic headers,
//! rejects symlinks on the profile directory, main DB, `-wal`, and `-shm`, copies up to
//! [`MAX_BROWSER_SQLITE_BYTES`] into a private `0700` temp directory (`0600` files) with
//! RAII [`Drop`] cleanup, and executes bounded read-only queries (`query_only = ON`,
//! tight busy timeout, and VM opcode progress deadline).

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use anyhow::Context;

use crate::fs_guard::{SqliteStamp, open_regular_nofollow, probe_sqlite_stamp, suffix_path};

pub const MAX_BROWSER_SQLITE_BYTES: u64 = 64 * 1024 * 1024;
pub const SQLITE_BUSY_TIMEOUT: Duration = Duration::from_millis(25);
pub const SQLITE_QUERY_TIMEOUT: Duration = Duration::from_millis(400);
const SQLITE_HEADER_MAGIC: &[u8; 16] = b"SQLite format 3\0";
const MIN_SQLITE_FILE_BYTES: u64 = 100;

static SNAPSHOT_COUNTER: AtomicU64 = AtomicU64::new(1);

pub(crate) struct PrivateSqliteSnapshot {
    dir: PathBuf,
    pub(crate) db_path: PathBuf,
}

impl Drop for PrivateSqliteSnapshot {
    fn drop(&mut self) {
        for suffix in ["", "-wal", "-shm", "-journal"] {
            let target = if suffix.is_empty() {
                self.db_path.clone()
            } else {
                suffix_path(&self.db_path, suffix)
            };
            let _ = std::fs::remove_file(target);
        }
        if !(crate::fs_guard::is_real_dir(&self.dir)) {
            return;
        }
        if let Ok(entries) = std::fs::read_dir(&self.dir) {
            for entry in entries.flatten() {
                let _ = std::fs::remove_file(entry.path());
            }
        }
        let _ = std::fs::remove_dir(&self.dir);
    }
}

#[derive(Debug, Clone)]
pub(crate) struct SqlCell {
    text: Option<String>,
    int: Option<i64>,
    float: Option<f64>,
}

impl SqlCell {
    pub(crate) fn as_str(&self) -> &str {
        self.text.as_deref().unwrap_or("")
    }

    pub(crate) fn as_i64(&self) -> i64 {
        if let Some(v) = self.int {
            return v;
        }
        if let Some(f) = self.float
            && f.is_finite()
        {
            return f as i64;
        }
        self.text
            .as_deref()
            .and_then(|s| s.trim().parse::<i64>().ok())
            .unwrap_or(0)
    }

    pub(crate) fn as_f64(&self) -> Option<f64> {
        if let Some(f) = self.float
            && f.is_finite()
        {
            return Some(f);
        }
        if let Some(v) = self.int {
            return Some(v as f64);
        }
        self.text
            .as_deref()
            .and_then(|s| s.trim().parse::<f64>().ok())
            .filter(|v| v.is_finite())
    }
}

pub(crate) type SqlRunner<'a> =
    dyn FnMut(&str, usize, &mut dyn FnMut(&[SqlCell]) -> bool) -> anyhow::Result<()> + 'a;

/// Validates `db_path`, copies it (plus `-wal`/`-shm`) into a private temp snapshot,
/// runs `query_fn` against a read-only SQLite connection, and cleans up all temp files on drop.
pub(crate) fn query_browser_sqlite_snapshot<T>(
    db_path: &Path,
    stamp_out: Option<&mut SqliteStamp>,
    query_fn: impl Fn(&mut SqlRunner<'_>) -> anyhow::Result<T>,
) -> anyhow::Result<T> {
    let stamp = probe_sqlite_stamp(db_path)?;
    if stamp.main.len < MIN_SQLITE_FILE_BYTES {
        anyhow::bail!("sqlite database is truncated ({} bytes)", stamp.main.len);
    }
    let wal_len = stamp.wal.map_or(0, |w| w.len);
    if stamp.main.len.saturating_add(wal_len) > MAX_BROWSER_SQLITE_BYTES {
        anyhow::bail!(
            "sqlite database exceeds {} byte cap",
            MAX_BROWSER_SQLITE_BYTES
        );
    }
    if let Some(out) = stamp_out {
        *out = stamp;
    }

    let snapshot = copy_to_private_snapshot(db_path)?;
    spark_plugin_sdk::sqlite_io::with_sqlite_readonly(
        &snapshot.db_path,
        "spark-cap-browser",
        |conn| {
            let _ = conn.busy_timeout(SQLITE_BUSY_TIMEOUT);
            conn.pragma_update(None, "query_only", true)
                .context("enable query_only pragma")?;
            let started = Instant::now();

            let mut runner = |sql: &str,
                              max_rows: usize,
                              on_row: &mut dyn FnMut(&[SqlCell]) -> bool|
             -> anyhow::Result<()> {
                if max_rows == 0 {
                    return Ok(());
                }
                if started.elapsed() >= SQLITE_QUERY_TIMEOUT {
                    anyhow::bail!("sqlite query timed out");
                }
                let mut stmt = conn.prepare(sql)?;
                if !stmt.readonly() {
                    anyhow::bail!("non-readonly SQL rejected");
                }
                let col_count = stmt.column_count();
                let limit_param = i64::try_from(max_rows).unwrap_or(500);
                let bind_count = stmt.parameter_count();
                let mut rows = if bind_count > 0 {
                    stmt.query([limit_param])?
                } else {
                    stmt.query([])?
                };
                let mut seen = 0usize;
                let mut cells = Vec::with_capacity(col_count);
                while seen < max_rows {
                    if started.elapsed() >= SQLITE_QUERY_TIMEOUT {
                        anyhow::bail!("sqlite query timed out");
                    }
                    let Some(row) = rows.next()? else {
                        break;
                    };
                    cells.clear();
                    for idx in 0..col_count {
                        let text = row.get::<_, Option<String>>(idx).ok().flatten();
                        let int = row.get::<_, Option<i64>>(idx).ok().flatten();
                        let float = row.get::<_, Option<f64>>(idx).ok().flatten();
                        cells.push(SqlCell { text, int, float });
                    }
                    seen += 1;
                    if !on_row(&cells) {
                        break;
                    }
                }
                Ok(())
            };
            query_fn(&mut runner)
        },
    )
}

fn copy_to_private_snapshot(source_db: &Path) -> anyhow::Result<PrivateSqliteSnapshot> {
    let dir = create_private_temp_dir()?;
    let dest_db = dir.join("snapshot.sqlite");
    let snapshot = PrivateSqliteSnapshot {
        dir,
        db_path: dest_db.clone(),
    };
    let mut remaining = MAX_BROWSER_SQLITE_BYTES;
    copy_file_0600_capped(source_db, &dest_db, &mut remaining, true)?;
    for suffix in ["-wal", "-shm"] {
        let sidecar = suffix_path(source_db, suffix);
        if let Ok(meta) = std::fs::symlink_metadata(&sidecar) {
            if meta.file_type().is_symlink() {
                anyhow::bail!("symlinked sqlite sidecar rejected");
            }
            if meta.file_type().is_file() {
                copy_file_0600_capped(
                    &sidecar,
                    &suffix_path(&dest_db, suffix),
                    &mut remaining,
                    false,
                )?;
            }
        }
    }
    Ok(snapshot)
}

pub(crate) fn current_thread_snapshot_prefix() -> String {
    static NEXT_TID: AtomicU64 = AtomicU64::new(1);
    std::thread_local! {
        static TID: u64 = NEXT_TID.fetch_add(1, Ordering::Relaxed);
    }
    let tid = TID.with(|id| *id);
    format!("spark-browser-db-{}-t{tid}-", std::process::id())
}

fn create_private_temp_dir() -> anyhow::Result<PathBuf> {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let seq = SNAPSHOT_COUNTER.fetch_add(1, Ordering::Relaxed);
    let prefix = current_thread_snapshot_prefix();
    let dir = std::env::temp_dir().join(format!("{prefix}{nanos}-{seq}"));
    #[cfg(unix)]
    {
        use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
        let mut builder = std::fs::DirBuilder::new();
        builder.mode(0o700);
        builder
            .create(&dir)
            .context("create private snapshot dir")?;
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700))
            .context("chmod 0700 snapshot dir")?;
    }
    #[cfg(not(unix))]
    {
        std::fs::DirBuilder::new()
            .create(&dir)
            .context("create private snapshot dir")?;
    }
    Ok(dir)
}

fn copy_file_0600_capped(
    source: &Path,
    dest: &Path,
    remaining: &mut u64,
    verify_sqlite_magic: bool,
) -> anyhow::Result<()> {
    let mut src = open_regular_nofollow(source)?;
    let mut first_block = [0u8; 16];
    if verify_sqlite_magic {
        src.read_exact(&mut first_block)
            .context("read sqlite magic header")?;
        if &first_block != SQLITE_HEADER_MAGIC {
            anyhow::bail!("corrupt or non-SQLite database header");
        }
        if *remaining < 16 {
            anyhow::bail!("sqlite database exceeds byte budget");
        }
    }

    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
        let nofollow = crate::fs_guard::unix_o_nofollow();
        if nofollow != 0 {
            opts.custom_flags(nofollow);
        }
    }
    let mut dst = opts.open(dest).context("create private snapshot file")?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        dst.set_permissions(std::fs::Permissions::from_mode(0o600))?;
    }

    let mut total_written = 0u64;
    if verify_sqlite_magic {
        std::io::Write::write_all(&mut dst, &first_block)?;
        total_written = 16;
        *remaining -= 16;
    }
    let limit = remaining.saturating_add(1);
    let mut limited = src.take(limit);
    let copied = std::io::copy(&mut limited, &mut dst).context("copy sqlite snapshot")?;
    if copied > *remaining {
        anyhow::bail!("sqlite database exceeds {MAX_BROWSER_SQLITE_BYTES} byte cap");
    }
    *remaining -= copied;
    total_written = total_written.saturating_add(copied);
    if verify_sqlite_magic && total_written < MIN_SQLITE_FILE_BYTES {
        anyhow::bail!("sqlite database is truncated ({total_written} bytes)");
    }
    Ok(())
}
