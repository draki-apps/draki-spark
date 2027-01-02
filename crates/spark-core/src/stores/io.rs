use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, RwLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::Context;

/// Maximum JSON store file size read into memory before parsing (8 MiB).
pub(crate) const MAX_STORE_FILE_BYTES: u64 = 8 * 1024 * 1024;
/// Maximum external VS Code / Neovim snippet file size read during import (4 MiB).
pub(super) const MAX_IMPORT_SNIPPET_BYTES: u64 = 4 * 1024 * 1024;
/// Minimum mtime age before a metadata stamp is guaranteed past coarse kernel timer ticks.
const MATURE_STAMP_AGE: Duration = Duration::from_millis(100);

pub(crate) enum StoreFileRead {
    Missing,
    Bytes(Vec<u8>),
    CorruptOrOversized,
    Symlink,
    IoError,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct FileStamp {
    pub(crate) len: u64,
    pub(crate) modified: Option<SystemTime>,
    #[cfg(unix)]
    pub(crate) dev: u64,
    #[cfg(unix)]
    pub(crate) ino: u64,
    #[cfg(unix)]
    pub(crate) ctime_sec: i64,
    #[cfg(unix)]
    pub(crate) ctime_nsec: i64,
}

impl FileStamp {
    pub(crate) fn from_metadata(meta: &fs::Metadata) -> Self {
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            Self {
                len: meta.len(),
                modified: meta.modified().ok(),
                dev: meta.dev(),
                ino: meta.ino(),
                ctime_sec: meta.ctime(),
                ctime_nsec: meta.ctime_nsec(),
            }
        }
        #[cfg(not(unix))]
        {
            Self {
                len: meta.len(),
                modified: meta.modified().ok(),
            }
        }
    }

    pub(crate) fn is_mature(&self) -> bool {
        let Some(modified) = self.modified else {
            return false;
        };
        SystemTime::now()
            .duration_since(modified)
            .is_ok_and(|age| age > MATURE_STAMP_AGE)
    }
}

pub(crate) enum StampProbe {
    Missing,
    Regular(FileStamp),
    Symlink,
    Other,
}

pub(crate) fn probe_regular_file_stamp(path: &Path) -> StampProbe {
    if parent_is_symlink(path) {
        return StampProbe::Symlink;
    }
    let meta = match fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return StampProbe::Missing,
        Err(_) => return StampProbe::Other,
    };
    if meta.file_type().is_symlink() {
        return StampProbe::Symlink;
    }
    if !meta.file_type().is_file() {
        return StampProbe::Other;
    }
    StampProbe::Regular(FileStamp::from_metadata(&meta))
}

pub(crate) fn lock_poison_tolerant<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

#[allow(dead_code)]
pub(crate) fn read_poison_tolerant<T>(lock: &RwLock<T>) -> std::sync::RwLockReadGuard<'_, T> {
    lock.read().unwrap_or_else(|poisoned| poisoned.into_inner())
}

#[allow(dead_code)]
pub(crate) fn write_poison_tolerant<T>(lock: &RwLock<T>) -> std::sync::RwLockWriteGuard<'_, T> {
    lock.write()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

pub(crate) fn parent_is_symlink(path: &Path) -> bool {
    path.parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .and_then(|parent| fs::symlink_metadata(parent).ok())
        .is_some_and(|meta| meta.file_type().is_symlink())
}

fn same_regular_file(sym_meta: &fs::Metadata, fd_meta: &fs::Metadata) -> bool {
    if !fd_meta.file_type().is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        sym_meta.dev() == fd_meta.dev() && sym_meta.ino() == fd_meta.ino()
    }
    #[cfg(not(unix))]
    {
        let _ = sym_meta;
        true
    }
}

/// Companion `.corrupt` backup path for a damaged store file.
pub(crate) fn corrupt_backup_path(path: &Path) -> PathBuf {
    let file_name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "store.json".to_owned());
    path.with_file_name(format!("{file_name}.corrupt"))
}

/// Reads `path` only when it is a regular non-symlink file within `max_bytes`.
pub(crate) fn read_bounded_bytes(path: &Path, max_bytes: u64) -> anyhow::Result<Vec<u8>> {
    if parent_is_symlink(path) {
        anyhow::bail!(
            "refusing to read inside symlinked directory for `{}`",
            path.display()
        );
    }
    let meta = fs::symlink_metadata(path).with_context(|| format!("stat {}", path.display()))?;
    if meta.file_type().is_symlink() || !meta.file_type().is_file() {
        anyhow::bail!("`{}` is not a regular file", path.display());
    }
    if meta.len() > max_bytes {
        anyhow::bail!(
            "`{}` ({} bytes) exceeds maximum size ({max_bytes} bytes)",
            path.display(),
            meta.len()
        );
    }
    let file = File::open(path).with_context(|| format!("open {}", path.display()))?;
    let fd_meta = file
        .metadata()
        .with_context(|| format!("fstat {}", path.display()))?;
    if !same_regular_file(&meta, &fd_meta) {
        anyhow::bail!(
            "`{}` changed inode or resolved through a symlink",
            path.display()
        );
    }
    let cap = usize::try_from(fd_meta.len().min(64 * 1024)).unwrap_or(0);
    let mut buf = Vec::with_capacity(cap);
    let limit = max_bytes.saturating_add(1);
    file.take(limit)
        .read_to_end(&mut buf)
        .with_context(|| format!("read {}", path.display()))?;
    if u64::try_from(buf.len()).unwrap_or(u64::MAX) > max_bytes {
        anyhow::bail!(
            "`{}` exceeds maximum size ({max_bytes} bytes)",
            path.display()
        );
    }
    Ok(buf)
}

/// Reads a persistent store JSON file with size bounds and symlink rejection.
///
/// Symlinks are never followed and never deleted; oversized regular files are
/// quarantined to `<filename>.corrupt` so callers can fall back cleanly.
pub(crate) fn read_store_file(path: &Path, max_bytes: u64) -> StoreFileRead {
    if parent_is_symlink(path) {
        return StoreFileRead::Symlink;
    }
    let meta = match fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return StoreFileRead::Missing,
        Err(_) => return StoreFileRead::IoError,
    };
    if meta.file_type().is_symlink() {
        return StoreFileRead::Symlink;
    }
    if !meta.file_type().is_file() {
        return StoreFileRead::IoError;
    }
    if meta.len() > max_bytes {
        backup_corrupt_file(path, None);
        return StoreFileRead::CorruptOrOversized;
    }
    let Ok(file) = File::open(path) else {
        return StoreFileRead::IoError;
    };
    let Ok(fd_meta) = file.metadata() else {
        return StoreFileRead::IoError;
    };
    if !same_regular_file(&meta, &fd_meta) {
        return StoreFileRead::Symlink;
    }
    let cap = usize::try_from(fd_meta.len().min(64 * 1024)).unwrap_or(0);
    let mut buf = Vec::with_capacity(cap);
    if file
        .take(max_bytes.saturating_add(1))
        .read_to_end(&mut buf)
        .is_err()
    {
        return StoreFileRead::IoError;
    }
    if u64::try_from(buf.len()).unwrap_or(u64::MAX) > max_bytes {
        backup_corrupt_file(path, None);
        return StoreFileRead::CorruptOrOversized;
    }
    StoreFileRead::Bytes(buf)
}

/// Preserves a corrupt store file at `<filename>.corrupt` and clears `path` so
/// subsequent reads and mutations recover cleanly without losing user bytes.
pub(crate) fn backup_corrupt_file(path: &Path, raw_bytes: Option<&[u8]>) -> Option<PathBuf> {
    if parent_is_symlink(path) {
        return None;
    }
    if fs::symlink_metadata(path)
        .ok()
        .is_some_and(|meta| meta.file_type().is_symlink())
    {
        return None;
    }
    let backup = corrupt_backup_path(path);
    if let Ok(meta) = fs::symlink_metadata(&backup) {
        if meta.file_type().is_symlink() {
            let _ = fs::remove_file(&backup);
        } else if meta.file_type().is_dir() {
            let _ = fs::remove_dir_all(&backup);
        }
    }
    if fs::rename(path, &backup).is_ok() {
        sync_parent_dir(&backup);
        return Some(backup);
    }
    if let Some(bytes) = raw_bytes
        && write_atomic(&backup, bytes).is_ok()
    {
        let _ = fs::remove_file(path);
        sync_parent_dir(path);
        return Some(backup);
    }
    None
}

/// Atomically persists `bytes` to `path` via an exclusive `0o600` sibling temporary file,
/// `sync_all`, `rename`, and parent directory sync (never truncating `path` in place).
pub(crate) fn write_atomic(path: &Path, bytes: &[u8]) -> anyhow::Result<()> {
    static TMP_SEQ: AtomicU64 = AtomicU64::new(0);

    ensure_writable_non_symlink_destination(path)?;
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        if parent_is_symlink(path) {
            anyhow::bail!(
                "refusing to write inside symlinked directory `{}`",
                parent.display()
            );
        }
        fs::create_dir_all(parent)
            .with_context(|| format!("create parent dir {}", parent.display()))?;
        if parent_is_symlink(path) {
            anyhow::bail!(
                "refusing to write inside symlinked directory `{}`",
                parent.display()
            );
        }
    }
    let file_name = path
        .file_name()
        .filter(|name| !name.is_empty())
        .ok_or_else(|| anyhow::anyhow!("target path `{}` has no file name", path.display()))?
        .to_string_lossy()
        .into_owned();
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|dur| dur.as_nanos())
        .unwrap_or(0);
    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp_path = path.with_file_name(format!(
        ".{file_name}.{}.{nanos:x}.{seq:x}.tmp",
        std::process::id()
    ));
    let write_res = (|| -> std::io::Result<()> {
        let mut opts = OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let mut file = opts.open(&tmp_path)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        Ok(())
    })();
    if let Err(err) = write_res {
        let _ = fs::remove_file(&tmp_path);
        return Err(err).with_context(|| format!("write {}", tmp_path.display()));
    }
    if let Err(err) = ensure_writable_non_symlink_destination(path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(err);
    }
    if let Err(err) = fs::rename(&tmp_path, path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(err).with_context(|| format!("rename into {}", path.display()));
    }
    sync_parent_dir(path);
    Ok(())
}

fn ensure_writable_non_symlink_destination(path: &Path) -> anyhow::Result<()> {
    if let Ok(dest_meta) = fs::symlink_metadata(path) {
        if dest_meta.file_type().is_symlink() {
            anyhow::bail!("refusing to overwrite symlink `{}`", path.display());
        }
        if dest_meta.file_type().is_dir() {
            anyhow::bail!("refusing to overwrite directory `{}`", path.display());
        }
    }
    Ok(())
}

fn sync_parent_dir(path: &Path) {
    #[cfg(unix)]
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
        && let Ok(dir) = File::open(parent)
    {
        let _ = dir.sync_all();
    }
    #[cfg(not(unix))]
    let _ = path;
}
