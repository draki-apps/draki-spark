use std::path::{Path, PathBuf};

use super::ClipboardStore;
use super::image_io::is_regular_nonempty_png;

/// Domain effect of executing a built-in `plugin_id == "clipboard"` action.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClipboardActionEffect {
    /// Store state changed (`toggle-pin`, `delete`, `clear-unpinned`); host should refresh search.
    Refreshed { toast: String },
    /// Copy the managed PNG at `path` onto the OS clipboard.
    CopyImage { path: PathBuf },
    /// Copy the managed PNG at `path` onto the OS clipboard, hide launcher, and paste.
    PasteImage { path: PathBuf },
}

pub(super) fn parse_entry_id(item_id: &str, payload: &str) -> anyhow::Result<i64> {
    if let Ok(id) = payload.trim().parse::<i64>() {
        return Ok(id);
    }
    if let Some(id) = item_id
        .trim()
        .strip_prefix("clipboard:")
        .and_then(|raw| raw.parse::<i64>().ok())
    {
        return Ok(id);
    }
    anyhow::bail!("invalid clipboard entry id")
}

pub(super) fn resolve_image_path(
    store: &ClipboardStore,
    item_id: &str,
    payload: &str,
) -> anyhow::Result<PathBuf> {
    if let Ok(id) = parse_entry_id(item_id, payload)
        && let Some(path) = store.image_path(id)?
        && is_regular_nonempty_png(&path)
    {
        return Ok(path);
    }
    let trimmed = payload.trim();
    if !trimmed.is_empty()
        && store.is_managed_image_path(trimmed)
        && is_regular_nonempty_png(Path::new(trimmed))
    {
        return Ok(PathBuf::from(trimmed));
    }
    anyhow::bail!("clipboard image is no longer available")
}

pub(super) fn execute_action(
    store: &ClipboardStore,
    item_id: &str,
    action_id: &str,
    payload: &str,
) -> anyhow::Result<ClipboardActionEffect> {
    match action_id {
        ClipboardStore::ACTION_TOGGLE_PIN => {
            let id = parse_entry_id(item_id, payload)?;
            let pinned = store.toggle_pin(id)?;
            let toast = if pinned { "Pinned" } else { "Unpinned" }.to_string();
            Ok(ClipboardActionEffect::Refreshed { toast })
        }
        ClipboardStore::ACTION_DELETE => {
            let id = parse_entry_id(item_id, payload)?;
            store.delete(id)?;
            Ok(ClipboardActionEffect::Refreshed {
                toast: "Deleted clipboard item".to_string(),
            })
        }
        ClipboardStore::ACTION_CLEAR_UNPINNED => {
            let toast = match store.clear_unpinned()? {
                0 => "No unpinned items to clear".to_string(),
                1 => "Cleared 1 unpinned item".to_string(),
                count => format!("Cleared {count} unpinned items"),
            };
            Ok(ClipboardActionEffect::Refreshed { toast })
        }
        ClipboardStore::ACTION_COPY_IMAGE => {
            let path = resolve_image_path(store, item_id, payload)?;
            Ok(ClipboardActionEffect::CopyImage { path })
        }
        ClipboardStore::ACTION_PASTE_IMAGE => {
            let path = resolve_image_path(store, item_id, payload)?;
            Ok(ClipboardActionEffect::PasteImage { path })
        }
        other => anyhow::bail!("unknown clipboard action: {other}"),
    }
}
