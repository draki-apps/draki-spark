//! Symlink-rejecting filesystem guards, bounded file reads, and poison-safe mtime/TTL caching.

use std::collections::HashMap;
use std::hash::Hash;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime};

use anyhow::Context;

/// Checks whether `path` is empty or contains any embedded NUL character.
pub(crate) fn has_invalid_path_bytes(path: &Path) -> bool {
    if path.as_os_str().is_empty() {
        return true;
    }
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        path.as_os_str().as_bytes().contains(&0)
    }
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        path.as_os_str().encode_wide().any(|unit| unit == 0)
    }
    #[cfg(not(any(unix, windows)))]
    {
        path.to_string_lossy().contains('\0')
    }
}

/// Returns `true` iff `path` exists, is a directory, and is NOT a symlink / reparse point.
pub(crate) fn is_real_dir(path: &Path) -> bool {
    if has_invalid_path_bytes(path) {
        return false;
    }
    std::fs::symlink_metadata(path)
        .is_ok_and(|meta| !meta.file_type().is_symlink() && meta.file_type().is_dir())
}

/// Returns `Some(Metadata)` iff `path` exists, is a regular file, is NOT a symlink,
/// and its immediate parent directory (when present) is also NOT a symlink.
pub(crate) fn real_regular_file_meta(path: &Path) -> Option<std::fs::Metadata> {
    if has_invalid_path_bytes(path) {
        return None;
    }
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
        && !is_real_dir(parent)
    {
        return None;
    }
    let meta = std::fs::symlink_metadata(path).ok()?;
    (!meta.file_type().is_symlink() && meta.file_type().is_file()).then_some(meta)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct FileStamp {
    pub len: u64,
    pub modified: Option<SystemTime>,
}

impl FileStamp {
    pub(crate) fn from_meta(meta: &std::fs::Metadata) -> Self {
        Self {
            len: meta.len(),
            modified: meta.modified().ok(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct SqliteStamp {
    pub main: FileStamp,
    pub wal: Option<FileStamp>,
}

pub(crate) fn suffix_path(path: &Path, suffix: &str) -> PathBuf {
    let mut os = path.as_os_str().to_os_string();
    os.push(suffix);
    PathBuf::from(os)
}

/// Computes a combined stamp for `db_path` + optional `-wal` sidecar, rejecting symlinks
/// on main DB, parent directory, `-wal`, or `-shm`.
pub(crate) fn probe_sqlite_stamp(db_path: &Path) -> anyhow::Result<SqliteStamp> {
    if has_invalid_path_bytes(db_path) {
        anyhow::bail!("invalid database path");
    }
    if let Some(parent) = db_path.parent()
        && !parent.as_os_str().is_empty()
        && !is_real_dir(parent)
    {
        anyhow::bail!("browser profile directory is missing or symlinked");
    }
    let meta = std::fs::symlink_metadata(db_path).context("stat sqlite database")?;
    if meta.file_type().is_symlink() {
        anyhow::bail!("symlinked sqlite database rejected");
    }
    if !meta.file_type().is_file() {
        anyhow::bail!("sqlite path is not a regular file");
    }
    let mut wal_stamp = None;
    for suffix in ["-wal", "-shm", "-journal"] {
        let sidecar = suffix_path(db_path, suffix);
        if let Ok(side_meta) = std::fs::symlink_metadata(&sidecar) {
            if side_meta.file_type().is_symlink() {
                anyhow::bail!("symlinked sqlite sidecar rejected");
            }
            if !side_meta.file_type().is_file() {
                anyhow::bail!("sqlite sidecar is not a regular file");
            }
            if suffix == "-wal" {
                wal_stamp = Some(FileStamp::from_meta(&side_meta));
            }
        }
    }
    Ok(SqliteStamp {
        main: FileStamp::from_meta(&meta),
        wal: wal_stamp,
    })
}

pub(crate) fn open_regular_nofollow(path: &Path) -> anyhow::Result<std::fs::File> {
    let mut opts = std::fs::OpenOptions::new();
    opts.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.custom_flags(unix_o_nofollow());
    }
    let file = opts.open(path).context("open regular file")?;
    let fmeta = file.metadata().context("fstat opened file")?;
    if !fmeta.is_file() {
        anyhow::bail!("opened handle is not a regular file");
    }
    Ok(file)
}

/// Reads a regular, non-symlink file with a strict `max_bytes` ceiling (TOCTOU-hardened).
pub(crate) fn read_regular_file_capped(
    path: &Path,
    max_bytes: u64,
) -> anyhow::Result<(Vec<u8>, FileStamp)> {
    let meta = real_regular_file_meta(path)
        .ok_or_else(|| anyhow::anyhow!("file is missing, not regular, or symlinked"))?;
    if meta.len() > max_bytes {
        anyhow::bail!("file exceeds {max_bytes} byte cap");
    }
    let file = open_regular_nofollow(path)?;
    let fmeta = file.metadata().context("fstat regular file")?;
    if fmeta.len() > max_bytes {
        anyhow::bail!("file exceeds {max_bytes} byte cap");
    }
    let stamp = FileStamp::from_meta(&fmeta);
    let cap = usize::try_from(fmeta.len().min(max_bytes)).unwrap_or(0);
    let mut out = Vec::with_capacity(cap.min(64 * 1024));
    let read_limit = max_bytes.saturating_add(1);
    file.take(read_limit)
        .read_to_end(&mut out)
        .context("bounded file read")?;
    if out.len() as u64 > max_bytes {
        anyhow::bail!("file grew past {max_bytes} byte cap during read");
    }
    Ok((out, stamp))
}

#[cfg(unix)]
pub(crate) const fn unix_o_nofollow() -> i32 {
    #[cfg(any(
        target_os = "macos",
        target_os = "ios",
        target_os = "freebsd",
        target_os = "openbsd",
        target_os = "netbsd",
        target_os = "dragonfly"
    ))]
    {
        0x0100
    }
    #[cfg(all(target_os = "linux", any(target_arch = "aarch64", target_arch = "arm")))]
    {
        0o400000
    }
    #[cfg(all(
        target_os = "linux",
        not(any(target_arch = "aarch64", target_arch = "arm"))
    ))]
    {
        0o400000
    }
    #[cfg(not(any(
        target_os = "macos",
        target_os = "ios",
        target_os = "freebsd",
        target_os = "openbsd",
        target_os = "netbsd",
        target_os = "dragonfly",
        target_os = "linux"
    )))]
    {
        0
    }
}

struct CacheSlot<S, V> {
    stamp: S,
    stored_at: Instant,
    value: V,
}

/// Poison-safe bounded cache keyed by `K` and validated against `(Stamp, TTL)`.
pub(crate) struct StampedCache<K, S, V> {
    entries: Mutex<HashMap<K, CacheSlot<S, V>>>,
    max_entries: usize,
    ttl: Duration,
}

impl<K: Eq + Hash + Clone, S: Eq + Copy, V: Clone> StampedCache<K, S, V> {
    pub(crate) fn new(max_entries: usize, ttl: Duration) -> Self {
        Self {
            entries: Mutex::new(HashMap::new()),
            max_entries: max_entries.max(1),
            ttl,
        }
    }

    pub(crate) fn get(&self, key: &K, current_stamp: S) -> Option<V> {
        let now = Instant::now();
        let guard = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        let slot = guard.get(key)?;
        (slot.stamp == current_stamp && now.saturating_duration_since(slot.stored_at) < self.ttl)
            .then(|| slot.value.clone())
    }

    pub(crate) fn insert(&self, key: K, stamp: S, value: V) {
        let now = Instant::now();
        let mut guard = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        if !guard.contains_key(&key) && guard.len() >= self.max_entries {
            let ttl = self.ttl;
            guard.retain(|_, slot| now.saturating_duration_since(slot.stored_at) < ttl);
            if guard.len() >= self.max_entries
                && let Some(oldest_key) = guard
                    .iter()
                    .min_by_key(|(_, slot)| slot.stored_at)
                    .map(|(k, _)| k.clone())
            {
                guard.remove(&oldest_key);
            }
        }
        guard.insert(
            key,
            CacheSlot {
                stamp,
                stored_at: now,
                value,
            },
        );
    }
}
