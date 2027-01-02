use std::path::PathBuf;

use anyhow::Context;
use rusqlite::params;

use super::ClipboardStore;
use super::hash::{content_hash, sha256_hex};
use super::history::{
    HeadClip, MAX_IMAGE_CLIP_BYTES, MAX_TEXT_CLIP_BYTES, is_excluded_app, load_runtime_meta,
    prune_unpinned,
};
use super::image_io::{is_regular_nonempty_png, remove_unreferenced_images, write_png_atomic};
use super::rows::{preview_text, stored_image_preview};
use super::timefmt::monotonic_timestamp;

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
    if content.len() > MAX_TEXT_CLIP_BYTES || content.trim().is_empty() {
        return Ok(false);
    }
    if source_app.is_some_and(is_excluded_app) {
        return Ok(false);
    }

    let hash = content_hash(content);
    let mut conn = store.lock();
    let mut meta = store.lock_meta();
    if let Some(head) = &meta.head
        && !head.is_image
        && head.hash == hash
        && (source_app.is_none() || source_app == head.source_app.as_deref())
    {
        return Ok(true);
    }

    let tx = conn
        .transaction()
        .context("failed to start clipboard transaction")?;
    let mut draft = meta.clone();
    let created_at = monotonic_timestamp(draft.max_created_at);
    draft.max_created_at = created_at;
    let preview = preview_text(content);
    let updated = {
        let mut stmt = tx
            .prepare_cached(
                "UPDATE clipboard_entries
                 SET created_at = ?1, source_app = COALESCE(?2, source_app), preview = ?3
                 WHERE content_hash = ?4",
            )
            .context("failed to prepare duplicate clipboard update")?;
        stmt.execute(params![created_at, source_app, preview, hash])
            .context("failed to refresh duplicate clipboard entry")?
    };

    let removed = if updated == 0 {
        {
            let mut stmt = tx
                .prepare_cached(
                    "INSERT INTO clipboard_entries
                        (content, content_hash, preview, source_app, pinned, created_at)
                     VALUES (?1, ?2, ?3, ?4, 0, ?5)",
                )
                .context("failed to prepare clipboard insert")?;
            stmt.execute(params![content, hash, preview, source_app, created_at])
                .context("failed to insert clipboard entry")?;
        }
        let id = tx.last_insert_rowid();
        draft.unpinned_count += 1;
        draft.unpinned_text_bytes += content.len();
        let evicted = prune_unpinned(&tx, &mut draft)?;
        draft.head = Some(HeadClip {
            id,
            hash,
            source_app: source_app.map(ToOwned::to_owned),
            is_image: false,
            width: 0,
            height: 0,
        });
        evicted
    } else {
        let (id, effective_source): (i64, Option<String>) = tx
            .prepare_cached("SELECT id, source_app FROM clipboard_entries WHERE content_hash = ?1")
            .context("failed to prepare duplicate clipboard lookup")?
            .query_row([&hash], |row| Ok((row.get(0)?, row.get(1)?)))
            .context("failed to read refreshed clipboard entry")?;
        draft.head = Some(HeadClip {
            id,
            hash,
            source_app: effective_source,
            is_image: false,
            width: 0,
            height: 0,
        });
        Vec::new()
    };

    tx.commit().context("failed to commit clipboard entry")?;
    *meta = draft;
    drop(meta);
    remove_unreferenced_images(&conn, &store.image_dir, &removed)?;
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
    if png_bytes.is_empty()
        || png_bytes.len() > MAX_IMAGE_CLIP_BYTES
        || source_app.is_some_and(is_excluded_app)
    {
        return Ok(None);
    }
    let hash = sha256_hex(png_bytes);
    let path = store.image_dir.join(format!("{hash}.png"));
    let ocr = ocr_text.unwrap_or("").trim();

    let mut conn = store.lock();
    let mut meta = store.lock_meta();
    if ocr.is_empty()
        && let Some(head) = &meta.head
        && head.is_image
        && head.hash == hash
        && (source_app.is_none() || source_app == head.source_app.as_deref())
        && (width == 0 || width == head.width)
        && (height == 0 || height == head.height)
        && is_regular_nonempty_png(&path)
    {
        return Ok(Some(ImageRecordOutcome {
            id: head.id,
            path,
            inserted: false,
        }));
    }

    write_png_atomic(&path, png_bytes)?;
    let path_str = path.to_string_lossy().into_owned();
    let tx = conn
        .transaction()
        .context("failed to start clipboard image transaction")?;
    let mut draft = meta.clone();
    let created_at = monotonic_timestamp(draft.max_created_at);
    draft.max_created_at = created_at;
    let preview = stored_image_preview(ocr, width, height);
    let updated = {
        let mut stmt = tx
            .prepare_cached(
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
            )
            .context("failed to prepare duplicate clipboard image update")?;
        stmt.execute(params![
            created_at,
            source_app,
            path_str,
            i64::from(width),
            i64::from(height),
            ocr,
            preview,
            hash
        ])
        .context("failed to refresh duplicate clipboard image")?
    };

    let (id, inserted, removed) = if updated == 0 {
        {
            let mut stmt = tx
                .prepare_cached(
                    "INSERT INTO clipboard_entries (
                        content, content_hash, preview, source_app, pinned, created_at,
                        entry_kind, image_path, image_width, image_height, ocr_text
                     ) VALUES (?1, ?2, ?3, ?4, 0, ?5, 'image', ?6, ?7, ?8, ?9)",
                )
                .context("failed to prepare clipboard image insert")?;
            stmt.execute(params![
                ocr,
                hash,
                preview,
                source_app,
                created_at,
                path_str,
                i64::from(width),
                i64::from(height),
                ocr
            ])
            .context("failed to insert clipboard image")?;
        }
        let id = tx.last_insert_rowid();
        draft.unpinned_count += 1;
        draft.unpinned_text_bytes += ocr.len();
        let evicted = prune_unpinned(&tx, &mut draft)?;
        draft.head = Some(HeadClip {
            id,
            hash,
            source_app: source_app.map(ToOwned::to_owned),
            is_image: true,
            width,
            height,
        });
        (id, true, evicted)
    } else {
        let (existing_id, effective_source, w, h): (i64, Option<String>, i64, i64) = tx
            .prepare_cached(
                "SELECT id, source_app, image_width, image_height
                 FROM clipboard_entries WHERE content_hash = ?1",
            )
            .context("failed to prepare duplicate clipboard image lookup")?
            .query_row([&hash], |row| {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
            })
            .context("failed to read duplicate clipboard image id")?;
        if !ocr.is_empty() {
            let mut reloaded = load_runtime_meta(&tx)?;
            reloaded.max_created_at = draft.max_created_at.max(reloaded.max_created_at);
            draft = reloaded;
            let evicted = prune_unpinned(&tx, &mut draft)?;
            draft.head = Some(HeadClip {
                id: existing_id,
                hash,
                source_app: effective_source,
                is_image: true,
                width: u32::try_from(w).unwrap_or(width),
                height: u32::try_from(h).unwrap_or(height),
            });
            (existing_id, false, evicted)
        } else {
            draft.head = Some(HeadClip {
                id: existing_id,
                hash,
                source_app: effective_source,
                is_image: true,
                width: u32::try_from(w).unwrap_or(width),
                height: u32::try_from(h).unwrap_or(height),
            });
            (existing_id, false, Vec::new())
        }
    };

    tx.commit().context("failed to commit clipboard image")?;
    *meta = draft;
    drop(meta);
    remove_unreferenced_images(&conn, &store.image_dir, &removed)?;
    Ok(Some(ImageRecordOutcome { id, path, inserted }))
}
