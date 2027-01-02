use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::Context;

/// Maximum JSON store file size read into memory before parsing (8 MiB).
pub(super) const MAX_STORE_FILE_BYTES: u64 = 8 * 1024 * 1024;
/// Maximum external VS Code / Neovim snippet file size read during import (4 MiB).
pub(super) const MAX_IMPORT_SNIPPET_BYTES: u64 = 4 * 1024 * 1024;

pub(super) enum StoreFileRead {
    Missing,
    Bytes(Vec<u8>),
    CorruptOrOversized,
    IoError,
}

pub(super) fn lock_poison_tolerant<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Companion `.corrupt` backup path for a damaged store JSON file.
pub(super) fn corrupt_backup_path(path: &Path) -> PathBuf {
    let file_name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "store.json".to_owned());
    path.with_file_name(format!("{file_name}.corrupt"))
}

/// Reads `path` only when it is a regular file within `max_bytes`, bounding the
/// byte stream with `Read::take` before any JSON parsing occurs.
pub(super) fn read_bounded_bytes(path: &Path, max_bytes: u64) -> anyhow::Result<Vec<u8>> {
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
    let cap = usize::try_from(meta.len().min(64 * 1024)).unwrap_or(0);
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

/// Reads a persistent store JSON file with size bounds, quarantining oversized
/// or non-regular files to `<filename>.corrupt` so callers can fall back cleanly.
pub(super) fn read_store_file(path: &Path, max_bytes: u64) -> StoreFileRead {
    let meta = match fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return StoreFileRead::Missing,
        Err(_) => return StoreFileRead::IoError,
    };
    if meta.file_type().is_symlink() {
        let _ = fs::remove_file(path);
        return StoreFileRead::CorruptOrOversized;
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
    let cap = usize::try_from(meta.len().min(64 * 1024)).unwrap_or(0);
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
pub(super) fn backup_corrupt_file(path: &Path, raw_bytes: Option<&[u8]>) -> Option<PathBuf> {
    let backup = corrupt_backup_path(path);
    if let Ok(meta) = fs::symlink_metadata(&backup)
        && (meta.file_type().is_symlink() || meta.file_type().is_dir())
    {
        if meta.file_type().is_dir() {
            let _ = fs::remove_dir_all(&backup);
        } else {
            let _ = fs::remove_file(&backup);
        }
    }
    if fs::rename(path, &backup).is_ok() {
        return Some(backup);
    }
    if let Some(bytes) = raw_bytes
        && write_atomic(&backup, bytes).is_ok()
    {
        let _ = fs::remove_file(path);
        return Some(backup);
    }
    None
}

/// Atomically persists `bytes` to `path` via a unique sibling temporary file,
/// `sync_all`, and `rename` (never truncating `path` in place).
pub(super) fn write_atomic(path: &Path, bytes: &[u8]) -> anyhow::Result<()> {
    static TMP_SEQ: AtomicU64 = AtomicU64::new(0);

    if let Ok(dest_meta) = fs::symlink_metadata(path) {
        if dest_meta.file_type().is_symlink() {
            anyhow::bail!("refusing to overwrite symlink `{}`", path.display());
        }
        if dest_meta.file_type().is_dir() {
            anyhow::bail!("refusing to overwrite directory `{}`", path.display());
        }
    }
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        if let Ok(parent_meta) = fs::symlink_metadata(parent)
            && parent_meta.file_type().is_symlink()
        {
            anyhow::bail!(
                "refusing to write inside symlinked directory `{}`",
                parent.display()
            );
        }
        fs::create_dir_all(parent)
            .with_context(|| format!("create parent dir {}", parent.display()))?;
    }
    let file_name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "spark-write".to_owned());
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
        let mut file = File::create(&tmp_path)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        Ok(())
    })();
    if let Err(err) = write_res {
        let _ = fs::remove_file(&tmp_path);
        return Err(err).with_context(|| format!("write {}", tmp_path.display()));
    }
    if let Err(err) = fs::rename(&tmp_path, path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(err).with_context(|| format!("rename into {}", path.display()));
    }
    Ok(())
}
