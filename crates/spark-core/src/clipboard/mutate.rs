use std::path::PathBuf;

use anyhow::Context;
use rusqlite::params;

use super::ClipboardStore;
use super::hash::{content_hash, sha256_hex};
use super::history::{is_excluded_app, prune_unpinned};
use super::image_io::write_png_atomic;
use super::rows::{preview_text, stored_image_preview};
use super::timefmt::next_timestamp;

pub(super) struct ImageRecordOutcome {
    pub(super) id: i64,
    pub(super) path: PathBuf,
    pub(super) inserted: bool,
}

pub(super) fn record(
    store: &ClipboardStore,
    content: &str,
    source_app: Option<&str>,
) -> anyhow::Result<bool> {
    if content.trim().is_empty() {
        return Ok(false);
    }
    if source_app.is_some_and(is_excluded_app) {
        return Ok(false);
    }

    let removed = {
        let mut conn = store.lock();
        let tx = conn
            .transaction()
            .context("failed to start clipboard transaction")?;
        let created_at = next_timestamp(&tx)?;
        let hash = content_hash(content);
        let preview = preview_text(content);
        let updated = tx
            .execute(
                "UPDATE clipboard_entries
                 SET created_at = ?1, source_app = COALESCE(?2, source_app), preview = ?3
                 WHERE content_hash = ?4",
                params![created_at, source_app, preview, hash],
            )
            .context("failed to refresh duplicate clipboard entry")?;
        if updated == 0 {
            tx.execute(
                "INSERT INTO clipboard_entries (content, content_hash, preview, source_app, pinned, created_at)
                 VALUES (?1, ?2, ?3, ?4, 0, ?5)",
                params![content, hash, preview, source_app, created_at],
            )
            .context("failed to insert clipboard entry")?;
        }
        let removed = prune_unpinned(&tx)?;
        tx.commit().context("failed to commit clipboard entry")?;
        removed
    };
    store.remove_image_files(&removed)?;
    Ok(true)
}

pub(super) fn record_image(
    store: &ClipboardStore,
    png_bytes: &[u8],
    width: u32,
    height: u32,
    source_app: Option<&str>,
    ocr_text: Option<&str>,
) -> anyhow::Result<Option<i64>> {
    Ok(
        record_image_inner(store, png_bytes, width, height, source_app, ocr_text)?
            .map(|outcome| outcome.id),
    )
}

pub(super) fn record_new_image(
    store: &ClipboardStore,
    png_bytes: &[u8],
    width: u32,
    height: u32,
    source_app: Option<&str>,
) -> anyhow::Result<Option<(i64, PathBuf)>> {
    Ok(
        record_image_inner(store, png_bytes, width, height, source_app, None)?
            .filter(|outcome| outcome.inserted)
            .map(|outcome| (outcome.id, outcome.path)),
    )
}

fn record_image_inner(
    store: &ClipboardStore,
    png_bytes: &[u8],
    width: u32,
    height: u32,
    source_app: Option<&str>,
    ocr_text: Option<&str>,
) -> anyhow::Result<Option<ImageRecordOutcome>> {
    if png_bytes.is_empty() || source_app.is_some_and(is_excluded_app) {
        return Ok(None);
    }
    let hash = sha256_hex(png_bytes);
    let path = store.image_dir.join(format!("{hash}.png"));
    let path_str = path.to_string_lossy().into_owned();
    let ocr = ocr_text.unwrap_or("").trim().to_string();
    let (id, inserted, removed) = {
        let mut conn = store.lock();
        write_png_atomic(&path, png_bytes)?;
        let tx = conn
            .transaction()
            .context("failed to start clipboard image transaction")?;
        let created_at = next_timestamp(&tx)?;
        let preview = stored_image_preview(&ocr, width, height);
        let updated = tx
            .execute(
                "UPDATE clipboard_entries
                 SET created_at = ?1,
                     source_app = COALESCE(?2, source_app),
                     image_path = ?3,
                     image_width = CASE WHEN ?4 > 0 THEN ?4 ELSE image_width END,
                     image_height = CASE WHEN ?5 > 0 THEN ?5 ELSE image_height END,
                     ocr_text = CASE WHEN ?6 != '' THEN ?6 ELSE ocr_text END,
                     content = CASE WHEN ?6 != '' THEN ?6 ELSE content END,
                     preview = CASE WHEN ?6 != '' THEN ?7 ELSE preview END
                 WHERE content_hash = ?8",
                params![
                    created_at,
                    source_app,
                    path_str,
                    i64::from(width),
                    i64::from(height),
                    ocr,
                    preview,
                    hash
                ],
            )
            .context("failed to refresh duplicate clipboard image")?;
        let (id, inserted) = if updated == 0 {
            tx.execute(
                "INSERT INTO clipboard_entries (
                    content, content_hash, preview, source_app, pinned, created_at,
                    entry_kind, image_path, image_width, image_height, ocr_text
                 ) VALUES (?1, ?2, ?3, ?4, 0, ?5, 'image', ?6, ?7, ?8, ?9)",
                params![
                    ocr,
                    hash,
                    preview,
                    source_app,
                    created_at,
                    path_str,
                    i64::from(width),
                    i64::from(height),
                    ocr
                ],
            )
            .context("failed to insert clipboard image")?;
            (tx.last_insert_rowid(), true)
        } else {
            let existing = tx
                .query_row(
                    "SELECT id FROM clipboard_entries WHERE content_hash = ?1",
                    [&hash],
                    |row| row.get(0),
                )
                .context("failed to read duplicate clipboard image id")?;
            (existing, false)
        };
        let removed = prune_unpinned(&tx)?;
        tx.commit().context("failed to commit clipboard image")?;
        (id, inserted, removed)
    };
    store.remove_image_files(&removed)?;
    Ok(Some(ImageRecordOutcome { id, path, inserted }))
}
