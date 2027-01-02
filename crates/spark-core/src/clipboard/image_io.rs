use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use anyhow::{Context, bail};
use rusqlite::Connection;

use super::timefmt::unix_now_millis;

static TMP_COUNTER: AtomicU64 = AtomicU64::new(1);

pub(super) fn ephemeral_image_dir() -> PathBuf {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!(
        "spark-clipboard-images-{}-{}-{n}",
        std::process::id(),
        unix_now_millis()
    ))
}

/// Validates that `candidate` is a direct `.png` child of `image_dir` with zero `..` traversal.
pub(super) fn is_safe_managed_png(image_dir: &Path, candidate: &Path) -> bool {
    if candidate
        .components()
        .any(|c| matches!(c, Component::ParentDir))
    {
        return false;
    }
    candidate.parent() == Some(image_dir)
        && candidate
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("png"))
}

pub(super) fn is_regular_nonempty_png(path: &Path) -> bool {
    std::fs::symlink_metadata(path)
        .is_ok_and(|meta| !meta.file_type().is_symlink() && meta.is_file() && meta.len() > 0)
}

pub(super) fn referenced_image_paths(conn: &Connection) -> anyhow::Result<Vec<String>> {
    let mut stmt = conn
        .prepare_cached(
            "SELECT image_path FROM clipboard_entries
             WHERE image_path IS NOT NULL AND image_path != ''",
        )
        .context("failed to prepare clipboard image lookup")?;
    stmt.query_map([], |row| row.get(0))
        .context("failed to query clipboard image paths")?
        .collect::<Result<Vec<_>, _>>()
        .context("failed to read clipboard image paths")
}

pub(super) fn unpinned_image_paths(conn: &Connection) -> anyhow::Result<Vec<String>> {
    let mut stmt = conn
        .prepare_cached(
            "SELECT image_path FROM clipboard_entries
             WHERE pinned = 0 AND image_path IS NOT NULL AND image_path != ''",
        )
        .context("failed to prepare unpinned clipboard image lookup")?;
    stmt.query_map([], |row| row.get(0))
        .context("failed to query unpinned clipboard image paths")?
        .collect::<Result<Vec<_>, _>>()
        .context("failed to read unpinned clipboard image paths")
}

pub(super) fn remove_unreferenced_images(
    conn: &Connection,
    image_dir: &Path,
    paths: &[String],
) -> anyhow::Result<()> {
    if paths.is_empty() {
        return Ok(());
    }
    let mut check_stmt = conn
        .prepare_cached("SELECT EXISTS(SELECT 1 FROM clipboard_entries WHERE image_path = ?1)")
        .context("failed to prepare clipboard image reference check")?;
    for path in paths {
        let candidate = Path::new(path);
        if !is_safe_managed_png(image_dir, candidate) {
            continue;
        }
        if std::fs::symlink_metadata(candidate).is_ok_and(|m| m.file_type().is_symlink()) {
            continue;
        }
        let still_referenced: i64 = check_stmt
            .query_row([path], |row| row.get(0))
            .context("failed to check clipboard image references")?;
        if still_referenced == 0 {
            match std::fs::remove_file(candidate) {
                Ok(()) => {}
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
                Err(err) => {
                    return Err(err)
                        .with_context(|| format!("failed to remove clipboard image {path}"));
                }
            }
        }
    }
    Ok(())
}

pub(super) fn write_png_atomic(path: &Path, bytes: &[u8]) -> anyhow::Result<()> {
    if let Ok(meta) = std::fs::symlink_metadata(path) {
        if meta.file_type().is_symlink() {
            bail!(
                "refusing to write clipboard image through symlink {}",
                path.display()
            );
        }
        if meta.is_file() && meta.len() > 0 {
            return Ok(());
        }
    }
    if let Some(parent) = path.parent() {
        if let Ok(meta) = std::fs::symlink_metadata(parent)
            && meta.file_type().is_symlink()
        {
            bail!(
                "refusing to write into symlinked clipboard image directory {}",
                parent.display()
            );
        }
        std::fs::create_dir_all(parent).with_context(|| {
            format!(
                "failed to create clipboard image directory {}",
                parent.display()
            )
        })?;
    }
    let seq = TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let tmp_name = format!(
        ".{}.{}.{seq}.tmp",
        path.file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("image"),
        std::process::id(),
    );
    let tmp = path.with_file_name(tmp_name);
    let write_result = (|| -> anyhow::Result<()> {
        let mut opts = OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let mut file = opts.open(&tmp).with_context(|| {
            format!(
                "failed to create temporary clipboard image {}",
                tmp.display()
            )
        })?;
        file.write_all(bytes).with_context(|| {
            format!(
                "failed to write temporary clipboard image {}",
                tmp.display()
            )
        })?;
        file.sync_all().with_context(|| {
            format!("failed to sync temporary clipboard image {}", tmp.display())
        })?;
        Ok(())
    })();
    if let Err(err) = write_result {
        let _ = std::fs::remove_file(&tmp);
        return Err(err);
    }
    if let Err(err) = std::fs::rename(&tmp, path) {
        let _ = std::fs::remove_file(&tmp);
        if is_regular_nonempty_png(path) {
            return Ok(());
        }
        return Err(err)
            .with_context(|| format!("failed to publish clipboard image {}", path.display()));
    }
    Ok(())
}
