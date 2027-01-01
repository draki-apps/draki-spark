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
