use std::path::PathBuf;

use anyhow::Context;
use rusqlite::{OptionalExtension, params};

use super::ClipboardStore;
use super::history::{MAX_TEXT_CLIP_BYTES, load_runtime_meta, prune_unpinned};
use super::image_io::{referenced_image_paths, remove_unreferenced_images, unpinned_image_paths};
use super::rows::{like_pattern, map_row, stored_image_preview};
use crate::model::SearchItem;

pub(super) fn image_path(store: &ClipboardStore, id: i64) -> anyhow::Result<Option<PathBuf>> {
    let conn = store.lock();
    let mut stmt = conn
        .prepare_cached(
            "SELECT image_path FROM clipboard_entries WHERE id = ?1 AND entry_kind = 'image'",
        )
        .context("failed to prepare clipboard image path query")?;
    let path: Option<Option<String>> = stmt
        .query_row([id], |row| row.get(0))
        .optional()
        .context("failed to read clipboard image path")?;
    Ok(path
        .flatten()
        .filter(|candidate| !candidate.is_empty() && store.is_managed_image_path(candidate))
        .map(PathBuf::from))
}

pub(super) fn update_ocr_text(
    store: &ClipboardStore,
    entry_id: i64,
    ocr_text: &str,
) -> anyhow::Result<()> {
    let ocr = ocr_text.trim();
    if ocr.len() > MAX_TEXT_CLIP_BYTES {
        anyhow::bail!("clipboard OCR payload exceeds {MAX_TEXT_CLIP_BYTES} bytes");
    }
    let mut conn = store.lock();
    let mut meta = store.lock_meta();
    let row: Option<(String, i64, i64)> = conn
        .prepare_cached(
            "SELECT entry_kind, image_width, image_height
             FROM clipboard_entries WHERE id = ?1",
        )
        .context("failed to prepare clipboard OCR lookup")?
        .query_row([entry_id], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?))
        })
        .optional()
        .context("failed to read clipboard entry for OCR update")?;
    let Some((kind, width, height)) = row else {
        anyhow::bail!("clipboard entry {entry_id} was not found");
    };
    let tx = conn
        .transaction()
        .context("failed to start clipboard OCR transaction")?;
    if kind == "image" {
        let preview = stored_image_preview(
            ocr,
            u32::try_from(width).unwrap_or(0),
            u32::try_from(height).unwrap_or(0),
        );
        tx.execute(
            "UPDATE clipboard_entries
             SET ocr_text = ?1, content = ?1, preview = ?2
             WHERE id = ?3",
            params![ocr, preview, entry_id],
        )
        .context("failed to update clipboard OCR text")?;
    } else {
        tx.execute(
            "UPDATE clipboard_entries SET ocr_text = ?1 WHERE id = ?2",
            params![ocr, entry_id],
        )
        .context("failed to update clipboard OCR text")?;
    }
    let mut refreshed = load_runtime_meta(&tx)?;
    refreshed.max_created_at = meta.max_created_at.max(refreshed.max_created_at);
    let removed = prune_unpinned(&tx, &mut refreshed)?;
    tx.commit()
        .context("failed to commit clipboard OCR update")?;
    *meta = refreshed;
    drop(meta);
    remove_unreferenced_images(&conn, &store.image_dir, &removed)
}

pub(super) fn search(
    store: &ClipboardStore,
    query: &str,
    limit: usize,
) -> anyhow::Result<Vec<SearchItem>> {
    if limit == 0 {
        return Ok(Vec::new());
    }
    let trimmed = query.trim();
    let sql_limit = i64::try_from(limit).unwrap_or(i64::MAX);
    let conn = store.lock();
    let mut items = Vec::with_capacity(limit.min(64));
    if trimmed.is_empty() {
        let mut stmt = conn
            .prepare_cached(
                "SELECT id, content, preview, source_app, pinned, created_at,
                        entry_kind, image_path, image_width, image_height, ocr_text
                 FROM clipboard_entries
                 ORDER BY pinned DESC, created_at DESC, id DESC
                 LIMIT ?1",
            )
            .context("failed to prepare clipboard history listing")?;
        let rows = stmt
            .query_map([sql_limit], map_row)
            .context("failed to query recent clipboard history")?;
        for row in rows {
            items.push(row.context("failed to read clipboard row")?);
        }
        return Ok(items);
    }

    let pattern = like_pattern(trimmed);
    let mut stmt = conn
        .prepare_cached(
            "SELECT id, content, preview, source_app, pinned, created_at,
                    entry_kind, image_path, image_width, image_height, ocr_text
             FROM clipboard_entries
             WHERE content LIKE ?1 ESCAPE '\\'
                OR ocr_text LIKE ?1 ESCAPE '\\'
                OR IFNULL(source_app, '') LIKE ?1 ESCAPE '\\'
             ORDER BY pinned DESC, created_at DESC, id DESC
             LIMIT ?2",
        )
        .context("failed to prepare clipboard search")?;
    let rows = stmt
        .query_map(params![pattern, sql_limit], map_row)
        .context("failed to query clipboard history")?;
    for row in rows {
        items.push(row.context("failed to read clipboard row")?);
    }
    Ok(items)
}

pub(super) fn toggle_pin(store: &ClipboardStore, id: i64) -> anyhow::Result<bool> {
    let mut conn = store.lock();
    let mut meta = store.lock_meta();
    let pinned: Option<i64> = conn
        .prepare_cached("SELECT pinned FROM clipboard_entries WHERE id = ?1")
        .context("failed to prepare clipboard pin lookup")?
        .query_row([id], |row| row.get(0))
        .optional()
        .context("failed to read clipboard pin state")?;
    let Some(pinned) = pinned else {
        anyhow::bail!("clipboard entry {id} was not found");
    };
    let next = i64::from(pinned == 0);
    let tx = conn
        .transaction()
        .context("failed to start clipboard pin transaction")?;
    tx.execute(
        "UPDATE clipboard_entries SET pinned = ?1 WHERE id = ?2",
        params![next, id],
    )
    .context("failed to update clipboard pin")?;
    let mut refreshed = load_runtime_meta(&tx)?;
    refreshed.max_created_at = meta.max_created_at.max(refreshed.max_created_at);
    let removed = prune_unpinned(&tx, &mut refreshed)?;
    tx.commit().context("failed to commit clipboard pin")?;
    *meta = refreshed;
    drop(meta);
    remove_unreferenced_images(&conn, &store.image_dir, &removed)?;
    Ok(next == 1)
}

pub(super) fn delete(store: &ClipboardStore, id: i64) -> anyhow::Result<()> {
    let conn = store.lock();
    let mut meta = store.lock_meta();
    let path: Option<Option<String>> = conn
        .prepare_cached("SELECT image_path FROM clipboard_entries WHERE id = ?1")
        .context("failed to prepare clipboard delete lookup")?
        .query_row([id], |row| row.get(0))
        .optional()
        .context("failed to read clipboard image path")?;
    conn.execute("DELETE FROM clipboard_entries WHERE id = ?1", [id])
        .context("failed to delete clipboard entry")?;
    let prev_max = meta.max_created_at;
    let mut refreshed = load_runtime_meta(&conn)?;
    refreshed.max_created_at = prev_max.max(refreshed.max_created_at);
    *meta = refreshed;
    drop(meta);
    let removed = match path.flatten() {
        Some(path) if !path.is_empty() => vec![path],
        _ => Vec::new(),
    };
    remove_unreferenced_images(&conn, &store.image_dir, &removed)
}

pub(super) fn clear_unpinned(store: &ClipboardStore) -> anyhow::Result<usize> {
    let conn = store.lock();
    let mut meta = store.lock_meta();
    let paths = unpinned_image_paths(&conn)?;
    let deleted = conn
        .execute("DELETE FROM clipboard_entries WHERE pinned = 0", [])
        .context("failed to clear unpinned clipboard entries")?;
    meta.head = None;
    meta.unpinned_count = 0;
    meta.unpinned_text_bytes = 0;
    drop(meta);
    remove_unreferenced_images(&conn, &store.image_dir, &paths)?;
    Ok(deleted)
}

pub(super) fn clear(store: &ClipboardStore) -> anyhow::Result<()> {
    let conn = store.lock();
    let mut meta = store.lock_meta();
    let paths = referenced_image_paths(&conn)?;
    conn.execute("DELETE FROM clipboard_entries", [])
        .context("failed to clear clipboard history")?;
    meta.head = None;
    meta.unpinned_count = 0;
    meta.unpinned_text_bytes = 0;
    drop(meta);
    remove_unreferenced_images(&conn, &store.image_dir, &paths)
}

pub(super) fn count(store: &ClipboardStore) -> anyhow::Result<usize> {
    let conn = store.lock();
    let total: i64 = conn
        .prepare_cached("SELECT COUNT(*) FROM clipboard_entries")
        .context("failed to prepare clipboard count")?
        .query_row([], |row| row.get(0))
        .context("failed to count clipboard entries")?;
    Ok(usize::try_from(total).unwrap_or(0))
}
