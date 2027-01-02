use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use anyhow::Context;

use super::{AppPreferences, CORRUPT_BACKUP_FILE_NAME, MAX_PREFERENCES_BYTES};

static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

pub(super) enum BoundedRead {
    MissingOrUnreadable,
    Oversized(Vec<u8>),
    Loaded(Vec<u8>),
}

pub(super) fn read_bounded(path: &Path, max_bytes: usize) -> BoundedRead {
    let Ok(file) = File::open(path) else {
        return BoundedRead::MissingOrUnreadable;
    };
    let Ok(meta) = file.metadata() else {
        return BoundedRead::MissingOrUnreadable;
    };
    if meta.is_dir() {
        return BoundedRead::MissingOrUnreadable;
    }
    let max_u64 = u64::try_from(max_bytes).unwrap_or(u64::MAX);
    let initial_cap = usize::try_from(meta.len()).unwrap_or(0).min(max_bytes + 1);
    let mut buf = Vec::with_capacity(initial_cap);
    if file
        .take(max_u64.saturating_add(1))
        .read_to_end(&mut buf)
        .is_err()
    {
        return BoundedRead::MissingOrUnreadable;
    }
    if buf.len() > max_bytes {
        buf.truncate(max_bytes);
        BoundedRead::Oversized(buf)
    } else {
        BoundedRead::Loaded(buf)
    }
}

pub(super) fn backup_existing_if_corrupt(config_dir: &Path, path: &Path) {
    match read_bounded(path, MAX_PREFERENCES_BYTES) {
        BoundedRead::MissingOrUnreadable => {}
        BoundedRead::Oversized(prefix) => backup_corrupt_bytes(config_dir, &prefix),
        BoundedRead::Loaded(bytes) => {
            if serde_json::from_slice::<AppPreferences>(&bytes).is_err() {
                backup_corrupt_bytes(config_dir, &bytes);
            }
        }
    }
}

pub(super) fn backup_corrupt_bytes(config_dir: &Path, bytes: &[u8]) {
    if bytes.is_empty() {
        return;
    }
    let backup_path = config_dir.join(CORRUPT_BACKUP_FILE_NAME);
    let _ = atomic_write(&backup_path, bytes);
}

fn next_temp_path(path: &Path) -> anyhow::Result<(PathBuf, File)> {
    let base_name = path
        .file_name()
        .context("preferences path has no file name")?
        .to_string_lossy();
    let pid = std::process::id();
    for _ in 0..16 {
        let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let candidate = path.with_file_name(format!(".{base_name}.{pid}.{seq}.tmp"));
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&candidate)
        {
            Ok(file) => return Ok((candidate, file)),
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(err) => {
                return Err(err).with_context(|| format!("create {}", candidate.display()));
            }
        }
    }
    anyhow::bail!("exhausted temporary file candidates for {}", path.display())
}

pub(super) fn atomic_write(path: &Path, bytes: &[u8]) -> anyhow::Result<()> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)
            .with_context(|| format!("create directory {}", parent.display()))?;
    }
    let (temporary, mut file) = next_temp_path(path)?;
    let write_result = (|| -> anyhow::Result<()> {
        file.write_all(bytes)
            .with_context(|| format!("write {}", temporary.display()))?;
        file.sync_all()
            .with_context(|| format!("sync {}", temporary.display()))?;
        Ok(())
    })();
    drop(file);
    if let Err(err) = write_result {
        let _ = fs::remove_file(&temporary);
        return Err(err);
    }
    if let Err(err) = fs::rename(&temporary, path) {
        let _ = fs::remove_file(&temporary);
        return Err(err).with_context(|| format!("replace {}", path.display()));
    }
    #[cfg(unix)]
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
        && let Ok(dir_file) = File::open(parent)
    {
        let _ = dir_file.sync_all();
    }
    Ok(())
}
