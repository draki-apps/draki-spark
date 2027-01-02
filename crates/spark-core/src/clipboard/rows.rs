use super::ClipboardStore;
use super::timefmt::format_timestamp;
use crate::model::{ItemAction, ItemKind, NamedAction, SearchItem};

const PREVIEW_CHARS: usize = 80;
const PIN_SCORE_BIAS: i64 = 1_000_000_000_000_000;

/// Extracts a collapsed single-line preview capped at `PREVIEW_CHARS` in O(1) time and memory,
/// stopping immediately once `PREVIEW_CHARS` characters have been emitted.
pub(super) fn preview_text(content: &str) -> String {
    let first_line = content
        .split(['\n', '\r'])
        .find(|line| !line.trim().is_empty())
        .unwrap_or(content);
    let mut out = String::with_capacity(PREVIEW_CHARS + 4);
    let mut char_count = 0_usize;
    for token in first_line.split_whitespace() {
        if char_count > 0 {
            if char_count >= PREVIEW_CHARS {
                return replace_tail_with_ellipsis(out);
            }
            out.push(' ');
            char_count += 1;
        }
        for ch in token.chars() {
            if char_count >= PREVIEW_CHARS {
                return replace_tail_with_ellipsis(out);
            }
            out.push(ch);
            char_count += 1;
        }
    }
    out
}

fn replace_tail_with_ellipsis(mut out: String) -> String {
    let _ = out.pop();
    out.push('…');
    out
}

pub(super) fn stored_image_preview(ocr: &str, width: u32, height: u32) -> String {
    if ocr.is_empty() {
        format!("Screenshot / Image ({width}×{height})")
    } else {
        preview_text(ocr)
    }
}

pub(super) fn like_pattern(query: &str) -> String {
    let mut escaped = String::with_capacity(query.len() + 2);
    escaped.push('%');
    for ch in query.chars() {
        if matches!(ch, '\\' | '%' | '_') {
            escaped.push('\\');
        }
        escaped.push(ch);
    }
    escaped.push('%');
    escaped
}

pub(super) fn map_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<SearchItem> {
    let id: i64 = row.get(0)?;
    let content: String = row.get(1)?;
    let preview: String = row.get(2)?;
    let source_app: Option<String> = row.get(3)?;
    let pinned_flag: i64 = row.get(4)?;
    let created_at: i64 = row.get(5)?;
    let entry_kind: String = row.get(6)?;
    let image_path: Option<String> = row.get(7)?;
    let image_width: i64 = row.get(8)?;
    let image_height: i64 = row.get(9)?;
    let ocr_text: String = row.get(10)?;
    if entry_kind == "image" {
        return Ok(image_item(
            id,
            source_app.as_deref(),
            pinned_flag != 0,
            created_at,
            image_path.as_deref().unwrap_or(""),
            u32::try_from(image_width).unwrap_or(0),
            u32::try_from(image_height).unwrap_or(0),
            &ocr_text,
        ));
    }
    Ok(clipboard_item(
        id,
        &content,
        &preview,
        source_app.as_deref(),
        pinned_flag != 0,
        created_at,
    ))
}

fn clipboard_plugin_action(
    prefix: &str,
    id: i64,
    label: &str,
    shortcut_hint: &str,
    action_id: &str,
    payload: String,
) -> NamedAction {
    NamedAction {
        id: format!("clipboard-{prefix}:{id}"),
        label: label.to_string(),
        shortcut_hint: shortcut_hint.to_string(),
        action: ItemAction::ExecutePlugin {
            plugin_id: ClipboardStore::PLUGIN_ID.to_string(),
            action_id: action_id.to_string(),
            payload,
        },
        icon_key: None,
    }
}

fn push_management_actions(actions: &mut Vec<NamedAction>, id: i64, pinned: bool) {
    let pin_label = if pinned { "Unpin" } else { "Pin" };
    actions.push(clipboard_plugin_action(
        "pin",
        id,
        pin_label,
        "⌘⇧P",
        ClipboardStore::ACTION_TOGGLE_PIN,
        id.to_string(),
    ));
    actions.push(clipboard_plugin_action(
        "delete",
        id,
        "Delete",
        "⌘⌫",
        ClipboardStore::ACTION_DELETE,
        id.to_string(),
    ));
    actions.push(clipboard_plugin_action(
        "clear-unpinned",
        id,
        "Clear Unpinned",
        "⌘⇧⌫",
        ClipboardStore::ACTION_CLEAR_UNPINNED,
        String::new(),
    ));
}

fn clipboard_item(
    id: i64,
    content: &str,
    preview: &str,
    source_app: Option<&str>,
    pinned: bool,
    created_at: i64,
) -> SearchItem {
    let title = if preview.is_empty() {
        content.to_string()
    } else {
        preview.to_string()
    };
    let subtitle = match (source_app, pinned) {
        (Some(app), true) => format!("{app} · Pinned"),
        (Some(app), false) => app.to_string(),
        (None, true) => "Pinned clipboard item".to_string(),
        (None, false) => "Clipboard".to_string(),
    };
    let score = if pinned {
        created_at.saturating_add(PIN_SCORE_BIAS)
    } else {
        created_at
    };
    let mut secondary_actions = vec![NamedAction {
        id: format!("clipboard-copy:{id}"),
        label: "Copy".to_string(),
        shortcut_hint: "⌘C".to_string(),
        action: ItemAction::CopyText {
            text: content.to_string(),
        },
        icon_key: None,
    }];
    push_management_actions(&mut secondary_actions, id, pinned);
    SearchItem {
        id: format!("clipboard:{id}"),
        title,
        subtitle,
        kind: ItemKind::Clipboard,
        icon_key: "clipboard".to_string(),
        path: None,
        preview_text: Some(content.to_string()),
        badge: pinned.then(|| "Pinned".to_string()),
        autocomplete: None,
        score,
        primary_action: ItemAction::PasteText {
            text: content.to_string(),
        },
        secondary_actions,
        control: None,
    }
}

#[allow(clippy::too_many_arguments)]
fn image_item(
    id: i64,
    source_app: Option<&str>,
    pinned: bool,
    created_at: i64,
    image_path: &str,
    width: u32,
    height: u32,
    ocr_text: &str,
) -> SearchItem {
    let ocr = ocr_text.trim();
    let resolution = format!("{width}×{height}");
    let title = if ocr.is_empty() {
        format!("Screenshot / Image ({resolution})")
    } else {
        format!("Image · {}", preview_text(ocr))
    };
    let when = format_timestamp(created_at);
    let subtitle = match source_app.map(str::trim).filter(|app| !app.is_empty()) {
        Some(app) => format!("{app} · {resolution} · {when}"),
        None => format!("{resolution} · {when}"),
    };
    let preview_text = if ocr.is_empty() {
        Some(resolution.clone())
    } else {
        Some(format!("{ocr}\n{resolution}"))
    };
    let badge = if pinned {
        Some("Pinned".to_string())
    } else if ocr.is_empty() {
        Some("Image".to_string())
    } else {
        Some("OCR".to_string())
    };
    let score = if pinned {
        created_at.saturating_add(PIN_SCORE_BIAS)
    } else {
        created_at
    };
    let primary_action = if !ocr.is_empty() {
        ItemAction::PasteText {
            text: ocr.to_string(),
        }
    } else if !image_path.is_empty() {
        ItemAction::OpenPath {
            path: image_path.to_string(),
        }
    } else {
        ItemAction::CopyText {
            text: String::new(),
        }
    };
    let mut secondary_actions = Vec::new();
    if !image_path.is_empty() {
        secondary_actions.push(clipboard_plugin_action(
            "paste-image",
            id,
            "Paste Image",
            "⌘⇧V",
            ClipboardStore::ACTION_PASTE_IMAGE,
            id.to_string(),
        ));
        secondary_actions.push(clipboard_plugin_action(
            "copy-image",
            id,
            "Copy Image",
            "⌘⇧C",
            ClipboardStore::ACTION_COPY_IMAGE,
            id.to_string(),
        ));
    }
    push_management_actions(&mut secondary_actions, id, pinned);
    if !ocr.is_empty() {
        secondary_actions.push(NamedAction {
            id: format!("clipboard-ocr:{id}"),
            label: "Copy OCR Text".to_string(),
            shortcut_hint: "⌘C".to_string(),
            action: ItemAction::CopyText {
                text: ocr.to_string(),
            },
            icon_key: None,
        });
    }
    if !image_path.is_empty() {
        secondary_actions.push(NamedAction {
            id: format!("clipboard-reveal:{id}"),
            label: "Reveal in Finder".to_string(),
            shortcut_hint: "⌘R".to_string(),
            action: ItemAction::RevealInFinder {
                path: image_path.to_string(),
            },
            icon_key: None,
        });
    }
    SearchItem {
        id: format!("clipboard:{id}"),
        title,
        subtitle,
        kind: ItemKind::Clipboard,
        icon_key: "clipboard".to_string(),
        path: (!image_path.is_empty()).then(|| image_path.to_string()),
        preview_text,
        badge,
        autocomplete: None,
        score,
        primary_action,
        secondary_actions,
        control: None,
    }
}
