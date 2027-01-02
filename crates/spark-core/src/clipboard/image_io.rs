use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use anyhow::Context;
use rusqlite::Connection;

use super::timefmt::unix_now_millis;

pub(super) fn ephemeral_image_dir() -> PathBuf {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!(
        "spark-clipboard-images-{}-{}-{n}",
        std::process::id(),
        unix_now_millis()
    ))
}

pub(super) fn referenced_image_paths(conn: &Connection) -> anyhow::Result<Vec<String>> {
    let mut stmt = conn
        .prepare(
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
        .prepare(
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
    for path in paths {
        let candidate = Path::new(path);
        if !candidate.starts_with(image_dir)
            || !candidate
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("png"))
        {
            continue;
        }
        let still: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM clipboard_entries WHERE image_path = ?1",
                [path],
                |row| row.get(0),
            )
            .context("failed to check clipboard image references")?;
        if still == 0 {
            match std::fs::remove_file(path) {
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
    if let Ok(meta) = std::fs::metadata(path)
        && meta.is_file()
        && meta.len() > 0
    {
        return Ok(());
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).with_context(|| {
            format!(
                "failed to create clipboard image directory {}",
                parent.display()
            )
        })?;
    }
    let tmp_name = format!(
        ".{}.{}.{}.tmp",
        path.file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("image"),
        std::process::id(),
        unix_now_millis()
    );
    let tmp = path.with_file_name(tmp_name);
    let write_result = (|| -> anyhow::Result<()> {
        let mut file = std::fs::File::create(&tmp).with_context(|| {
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
        if path.is_file() {
            return Ok(());
        }
        return Err(err)
            .with_context(|| format!("failed to publish clipboard image {}", path.display()));
    }
    Ok(())
}
