use anyhow::Context;
use rusqlite::Connection;

use super::ClipboardStore;

pub const MAX_UNPINNED_ENTRIES: usize = 1_000;
pub const MAX_TEXT_CLIP_BYTES: usize = 2 * 1024 * 1024;
pub const MAX_IMAGE_CLIP_BYTES: usize = 24 * 1024 * 1024;
pub const MAX_UNPINNED_TEXT_BYTES: usize = 16 * 1024 * 1024;

#[derive(Debug, Clone, Default)]
pub(super) struct HeadClip {
    pub(super) id: i64,
    pub(super) hash: String,
    pub(super) source_app: Option<String>,
    pub(super) is_image: bool,
    pub(super) width: u32,
    pub(super) height: u32,
}

#[derive(Debug, Clone, Default)]
pub(super) struct ClipRuntimeMeta {
    pub(super) head: Option<HeadClip>,
    pub(super) max_created_at: i64,
    pub(super) unpinned_count: usize,
    pub(super) unpinned_text_bytes: usize,
}

pub(super) fn load_runtime_meta(conn: &Connection) -> anyhow::Result<ClipRuntimeMeta> {
    let (max_created_at, unpinned_count, unpinned_bytes): (i64, i64, i64) = conn
        .query_row(
            "SELECT
                COALESCE(MAX(created_at), 0),
                COALESCE(SUM(CASE WHEN pinned = 0 THEN 1 ELSE 0 END), 0),
                COALESCE(SUM(CASE WHEN pinned = 0 THEN LENGTH(CAST(content AS BLOB)) ELSE 0 END), 0)
             FROM clipboard_entries",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .context("failed to load clipboard runtime metadata")?;
    Ok(ClipRuntimeMeta {
        head: None,
        max_created_at,
        unpinned_count: usize::try_from(unpinned_count).unwrap_or(0),
        unpinned_text_bytes: usize::try_from(unpinned_bytes).unwrap_or(0),
    })
}

/// Zero-allocation password-manager source check across display names, `.app`/`.exe`/`.desktop`
/// paths, helper suffixes, and reverse-DNS bundle/Flatpak identifiers.
pub(super) fn is_excluded_app(source_app: &str) -> bool {
    let trimmed = source_app.trim();
    if trimmed.is_empty() {
        return false;
    }
    let leaf = trimmed.rsplit(['/', '\\']).next().unwrap_or(trimmed).trim();
    let stem = strip_app_extension(leaf).trim();
    if stem.is_empty() {
        return false;
    }
    if ClipboardStore::default_excluded_apps()
        .iter()
        .any(|excluded| has_boundary_prefix_ignore_ascii_case(stem, excluded))
    {
        return true;
    }
    if stem.contains('.') {
        if stem.eq_ignore_ascii_case("com.apple.passwords") {
            return true;
        }
        return stem.split('.').any(|seg| {
            seg.eq_ignore_ascii_case("1password")
                || seg.eq_ignore_ascii_case("onepassword")
                || seg.eq_ignore_ascii_case("onepassword7")
                || seg.eq_ignore_ascii_case("onepassword8")
                || seg.eq_ignore_ascii_case("bitwarden")
                || seg.eq_ignore_ascii_case("keepassxc")
                || seg.eq_ignore_ascii_case("keychainaccess")
                || seg.eq_ignore_ascii_case("dashlane")
                || seg.eq_ignore_ascii_case("lastpass")
        });
    }
    false
}

fn strip_app_extension(name: &str) -> &str {
    for suffix in [".desktop", ".app", ".exe"] {
        if name.len() > suffix.len()
            && name.as_bytes()[name.len() - suffix.len()..].eq_ignore_ascii_case(suffix.as_bytes())
        {
            return &name[..name.len() - suffix.len()];
        }
    }
    name
}

fn has_boundary_prefix_ignore_ascii_case(candidate: &str, prefix: &str) -> bool {
    if candidate.len() < prefix.len() {
        return false;
    }
    let (head, tail) = candidate.as_bytes().split_at(prefix.len());
    if !head.eq_ignore_ascii_case(prefix.as_bytes()) {
        return false;
    }
    tail.first()
        .is_none_or(|&next| matches!(next, b' ' | b'-' | b'_' | b'.'))
}

/// Enforces both the 1,000-entry unpinned ring cap and the 16 MiB unpinned text byte budget
/// in amortized O(1) by scanning `idx_clipboard_entries_order` from oldest unpinned entries,
/// always preserving 100% of pinned entries (`pinned = 1`) and keeping at least the newest clip.
pub(super) fn prune_unpinned(
    tx: &rusqlite::Transaction<'_>,
    meta: &mut ClipRuntimeMeta,
) -> anyhow::Result<Vec<String>> {
    if meta.unpinned_count <= MAX_UNPINNED_ENTRIES
        && meta.unpinned_text_bytes <= MAX_UNPINNED_TEXT_BYTES
    {
        return Ok(Vec::new());
    }

    let mut to_delete: Vec<(i64, usize, String)> = Vec::new();
    {
        let mut stmt = tx
            .prepare_cached(
                "SELECT id, LENGTH(CAST(content AS BLOB)), COALESCE(image_path, '')
                 FROM clipboard_entries
                 WHERE pinned = 0
                 ORDER BY created_at ASC, id ASC",
            )
            .context("failed to prepare clipboard ring eviction")?;
        let mut rows = stmt
            .query([])
            .context("failed to query oldest unpinned clipboard entries")?;
        let mut rem_count = meta.unpinned_count;
        let mut rem_bytes = meta.unpinned_text_bytes;
        while rem_count > 1
            && (rem_count > MAX_UNPINNED_ENTRIES || rem_bytes > MAX_UNPINNED_TEXT_BYTES)
        {
            let Some(row) = rows
                .next()
                .context("failed to step clipboard ring eviction")?
            else {
                break;
            };
            let id: i64 = row.get(0).context("failed to read evicted id")?;
            let len_i64: i64 = row.get(1).context("failed to read evicted byte length")?;
            let img_path: String = row.get(2).context("failed to read evicted image path")?;
            let byte_len = usize::try_from(len_i64).unwrap_or(0);
            rem_count = rem_count.saturating_sub(1);
            rem_bytes = rem_bytes.saturating_sub(byte_len);
            to_delete.push((id, byte_len, img_path));
        }
    }

    if to_delete.is_empty() {
        return Ok(Vec::new());
    }

    let mut del_stmt = tx
        .prepare_cached("DELETE FROM clipboard_entries WHERE id = ?1 AND pinned = 0")
        .context("failed to prepare clipboard eviction delete")?;
    let mut removed_paths = Vec::new();
    for (id, byte_len, img_path) in to_delete {
        let deleted = del_stmt
            .execute([id])
            .context("failed to delete evicted clipboard entry")?;
        if deleted > 0 {
            meta.unpinned_count = meta.unpinned_count.saturating_sub(1);
            meta.unpinned_text_bytes = meta.unpinned_text_bytes.saturating_sub(byte_len);
            if !img_path.is_empty() {
                removed_paths.push(img_path);
            }
        }
    }
    Ok(removed_paths)
}
