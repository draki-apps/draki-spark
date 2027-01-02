use std::fs::{self, OpenOptions};
use std::io::{ErrorKind, Write};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, bail};

pub(super) const MAX_NOTE_FILE_BYTES: u64 = 8 * 1024 * 1024;
static TMP_SEQ: AtomicU64 = AtomicU64::new(1);

/// Rejects a symlinked or non-directory `notes_dir` leaf without rejecting OS temp-dir
/// ancestor links (such as macOS `/var` -> `/private/var`).
pub(super) fn ensure_notes_dir_not_symlink(notes_dir: &Path) -> anyhow::Result<()> {
    let meta = match fs::symlink_metadata(notes_dir) {
        Ok(meta) => meta,
        Err(err) if err.kind() == ErrorKind::NotFound => return Ok(()),
        Err(err) => return Err(err).context("inspect notes directory"),
    };
    if meta.file_type().is_symlink() {
        bail!("notes directory is a symlink and will not be accessed");
    }
    if !meta.is_dir() {
        bail!("notes directory path is not a directory");
    }
    Ok(())
}

/// Reads a UTF-8 file after verifying via `symlink_metadata` that it is a regular file
/// (rejecting symlinks, directories, and oversized files).
pub fn read_regular_utf8(path: &Path, label: &str) -> anyhow::Result<Option<(String, i64, i64)>> {
    let meta = match fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(err) if err.kind() == ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(err).with_context(|| format!("inspect {label}")),
    };
    if meta.file_type().is_symlink() {
        bail!("{label} is a symlink and will not be loaded");
    }
    if !meta.is_file() {
        bail!("{label} is not a regular file");
    }
    if meta.len() > MAX_NOTE_FILE_BYTES {
        bail!("{label} exceeds maximum note size ({MAX_NOTE_FILE_BYTES} bytes)");
    }
    let modified_ms = meta
        .modified()
        .ok()
        .and_then(system_time_to_ms)
        .unwrap_or(0);
    let created_ms = meta
        .created()
        .ok()
        .and_then(system_time_to_ms)
        .unwrap_or(modified_ms);
    let content = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(err) if err.kind() == ErrorKind::InvalidData => {
            bail!("{label} is not valid UTF-8 Markdown");
        }
        Err(err) => return Err(err).with_context(|| format!("read {label}")),
    };
    Ok(Some((content, modified_ms, created_ms)))
}

/// Atomically writes `bytes` to `path` using a hidden sibling temp file, `0600` permissions
/// on Unix, `sync_all()`, `rename`, and parent directory sync so crashes never corrupt notes.
pub fn atomic_write_note_bytes(path: &Path, bytes: &[u8]) -> anyhow::Result<()> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        ensure_notes_dir_not_symlink(parent)?;
        fs::create_dir_all(parent).context("create notes directory")?;
        ensure_notes_dir_not_symlink(parent)?;
    }
    if let Ok(meta) = fs::symlink_metadata(path)
        && meta.file_type().is_symlink()
    {
        bail!("refusing to overwrite symlink note target");
    }
    let file_name = path
        .file_name()
        .context("target note path has no filename")?
        .to_string_lossy();
    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp_name = format!(".{file_name}.spark-tmp-{}-{seq}", std::process::id());
    let tmp_path = path.with_file_name(tmp_name);

    if let Err(err) = write_and_sync_private(&tmp_path, bytes) {
        let _ = fs::remove_file(&tmp_path);
        return Err(err);
    }
    if let Ok(meta) = fs::symlink_metadata(path)
        && meta.file_type().is_symlink()
    {
        let _ = fs::remove_file(&tmp_path);
        bail!("refusing to overwrite symlink note target");
    }
    if let Err(err) = fs::rename(&tmp_path, path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(err).context("replace note atomically");
    }
    restrict_owner_only(path)?;
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fsync_directory(parent)?;
    }
    Ok(())
}

fn write_and_sync_private(path: &Path, bytes: &[u8]) -> anyhow::Result<()> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(path).context("create atomic note temp file")?;
    file.write_all(bytes)
        .context("write atomic note temp file")?;
    file.sync_all().context("fsync atomic note temp file")?;
    restrict_owner_only(path)
}

fn restrict_owner_only(path: &Path) -> anyhow::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o600))
            .context("set 0600 permissions on note file")?;
    }
    #[cfg(not(unix))]
    {
        let _ = path;
    }
    Ok(())
}

fn fsync_directory(dir: &Path) -> anyhow::Result<()> {
    #[cfg(unix)]
    {
        let file = fs::File::open(dir).context("open notes directory")?;
        if let Err(err) = file.sync_all() {
            match err.kind() {
                ErrorKind::InvalidInput | ErrorKind::Unsupported => Ok(()),
                _ => Err(err).context("fsync notes directory"),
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

pub fn unix_now_ms() -> i64 {
    system_time_to_ms(SystemTime::now()).unwrap_or(0)
}

fn system_time_to_ms(time: SystemTime) -> Option<i64> {
    let millis = time.duration_since(UNIX_EPOCH).ok()?.as_millis();
    i64::try_from(millis).ok()
}

/// Formats `unix_ms` as UTC `YYYYMMDD-HHMMSS` for conflict & fallback note filenames.
pub fn format_utc_compact_timestamp(unix_ms: i64) -> String {
    let secs = unix_ms.div_euclid(1_000);
    let days = secs.div_euclid(86_400);
    let tod = secs.rem_euclid(86_400) as u64;
    let hour = tod / 3_600;
    let minute = (tod % 3_600) / 60;
    let second = tod % 60;
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let year_base = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if month <= 2 { year_base + 1 } else { year_base };
    format!("{year:04}{month:02}{day:02}-{hour:02}{minute:02}{second:02}")
}
