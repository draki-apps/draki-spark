use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, bail};
use serde::Serialize;

static TMP_SEQ: AtomicU64 = AtomicU64::new(1);

pub(super) fn encode_pretty(value: &impl Serialize) -> anyhow::Result<Vec<u8>> {
    let mut text = serde_json::to_string_pretty(value).context("encode JSON")?;
    if !text.ends_with('\n') {
        text.push('\n');
    }
    Ok(text.into_bytes())
}

pub(super) fn reject_if_symlink(path: &Path, label: &str) -> anyhow::Result<()> {
    if let Ok(meta) = fs::symlink_metadata(path)
        && meta.file_type().is_symlink()
    {
        bail!("{label} is a symlink and will not be modified");
    }
    Ok(())
}

pub(super) fn atomic_write(path: &Path, bytes: &[u8], owner_only: bool) -> anyhow::Result<()> {
    if let Ok(meta) = fs::symlink_metadata(path)
        && meta.file_type().is_symlink()
    {
        bail!("refusing to overwrite symlink {}", path.display());
    }
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        if let Ok(meta) = fs::symlink_metadata(parent)
            && meta.file_type().is_symlink()
        {
            bail!(
                "refusing to write inside symlinked directory {}",
                parent.display()
            );
        }
        fs::create_dir_all(parent)
            .with_context(|| format!("create directory {}", parent.display()))?;
    }
    let file_name = path
        .file_name()
        .context("path has no file name")?
        .to_string_lossy();
    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let temporary_name = format!(".{file_name}.spark-tmp-{}-{seq}", std::process::id());
    let temporary = path.with_file_name(temporary_name);
    if let Err(err) = write_tmp(&temporary, bytes, owner_only) {
        let _ = fs::remove_file(&temporary);
        return Err(err);
    }
    if owner_only && let Err(err) = restrict_owner_permissions(&temporary) {
        let _ = fs::remove_file(&temporary);
        return Err(err);
    }
    if let Err(err) = fs::rename(&temporary, path) {
        let _ = fs::remove_file(&temporary);
        return Err(err).with_context(|| format!("replace {}", path.display()));
    }
    if owner_only {
        restrict_owner_permissions(path)?;
    }
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fsync_dir(parent)?;
    }
    Ok(())
}

fn write_tmp(path: &Path, bytes: &[u8], owner_only: bool) -> anyhow::Result<()> {
    let mut file = open_write_exclusive(path, owner_only)?;
    file.write_all(bytes)
        .with_context(|| format!("write {}", path.display()))?;
    file.sync_all()
        .with_context(|| format!("sync {}", path.display()))?;
    Ok(())
}

fn open_write_exclusive(path: &Path, owner_only: bool) -> anyhow::Result<File> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    if owner_only {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    #[cfg(not(unix))]
    let _ = owner_only;
    options
        .open(path)
        .with_context(|| format!("create {}", path.display()))
}

fn restrict_owner_permissions(path: &Path) -> anyhow::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o600))
            .with_context(|| format!("set owner-only permissions on {}", path.display()))?;
    }
    #[cfg(not(unix))]
    {
        let _ = path;
    }
    Ok(())
}

fn fsync_dir(dir: &Path) -> anyhow::Result<()> {
    #[cfg(unix)]
    {
        use std::io::ErrorKind;
        let file = File::open(dir).with_context(|| format!("open directory {}", dir.display()))?;
        if let Err(err) = file.sync_all() {
            match err.kind() {
                ErrorKind::InvalidInput | ErrorKind::Unsupported => Ok(()),
                _ => Err(err).context(format!("sync directory {}", dir.display())),
            }
        } else {
            Ok(())
        }
    }
    #[cfg(not(unix))]
    {
        let _ = dir;
        Ok(())
    }
}

pub(super) fn unix_now_ms() -> anyhow::Result<i64> {
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .context("system clock is before the Unix epoch")?
        .as_millis();
    i64::try_from(millis).context("system clock is too far in the future")
}
