use anyhow::Context;

use super::ClipboardStore;

const MAX_UNPINNED_ENTRIES: i64 = 1000;

pub(super) fn is_excluded_app(source_app: &str) -> bool {
    let normalized = normalize_app_name(source_app);
    if normalized.is_empty() {
        return false;
    }
    ClipboardStore::default_excluded_apps()
        .iter()
        .any(|excluded| {
            let excluded = excluded.to_ascii_lowercase();
            normalized == excluded
                || normalized.starts_with(&(excluded.clone() + " "))
                || normalized.starts_with(&(excluded.clone() + "-"))
        })
}

fn normalize_app_name(source_app: &str) -> String {
    let normalized = source_app.trim().to_ascii_lowercase();
    let stripped = normalized
        .strip_suffix(".app")
        .or_else(|| normalized.strip_suffix(".exe"))
        .unwrap_or(&normalized);
    stripped.trim().to_string()
}

pub(super) fn prune_unpinned(tx: &rusqlite::Transaction<'_>) -> anyhow::Result<Vec<String>> {
    let mut stmt = tx
        .prepare(
            "SELECT image_path FROM clipboard_entries
             WHERE pinned = 0
               AND image_path IS NOT NULL
               AND image_path != ''
               AND id NOT IN (
                   SELECT id FROM clipboard_entries
                   WHERE pinned = 0
                   ORDER BY created_at DESC, id DESC
                   LIMIT ?1
               )",
        )
        .context("failed to prepare clipboard prune")?;
    let paths = stmt
        .query_map([MAX_UNPINNED_ENTRIES], |row| row.get::<_, String>(0))
        .context("failed to query clipboard rows over the history cap")?
        .collect::<Result<Vec<_>, _>>()
        .context("failed to read clipboard rows over the history cap")?;
    drop(stmt);
    tx.execute(
        "DELETE FROM clipboard_entries
         WHERE pinned = 0
           AND id NOT IN (
               SELECT id FROM clipboard_entries
               WHERE pinned = 0
               ORDER BY created_at DESC, id DESC
               LIMIT ?1
           )",
        [MAX_UNPINNED_ENTRIES],
    )
    .context("failed to enforce clipboard history cap")?;
    Ok(paths)
}
