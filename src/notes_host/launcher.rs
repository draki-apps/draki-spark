use spark_core::{
    ItemAction, ItemKind, NamedAction, QueryResponse, SearchItem, SparkEngine, TriggerBadge,
    TriggerKind,
};

use super::super::ActionFeedback;
use super::{NotesOpenTarget, active_notes_store, open_notes_with_target};

pub const NOTES_HOST_PLUGIN_ID: &str = "spark-notes";

const OPEN_WINDOW_ACTION: &str = "open-window";
const OPEN_NOTE_ACTION: &str = "open-note";
const NEW_NOTE_ACTION: &str = "new-note";
const DAILY_NOTE_ACTION: &str = "daily-note";

const OPEN_WINDOW_ITEM_ID: &str = "spark-notes:open-window";

fn parse_notes_trigger_terms(query: &str) -> Option<(&str, &str)> {
    let trimmed = query.trim_start();
    let (head, rest) = match trimmed.split_once(char::is_whitespace) {
        Some((kw, tail)) => (kw, tail.trim()),
        None => (trimmed, ""),
    };
    matches!(
        head.to_ascii_lowercase().as_str(),
        "note" | "notes" | "memo"
    )
    .then_some((head, rest))
}

/// Augments `note` trigger queries and global `"quick notes"` / `"速记"` searches with
/// floating `/notes` window launch actions without modifying any bundled WASM plugin files.
pub fn augment_notes_response(query: &str, mut response: QueryResponse) -> QueryResponse {
    let zh = spark_core::is_zh_display_locale();
    if let Some((keyword, terms)) = parse_notes_trigger_terms(query) {
        if response.trigger_badge.is_none() && (query.ends_with(' ') || !terms.is_empty()) {
            response.trigger_badge = Some(notes_trigger_badge(keyword, zh));
        }
        enrich_wasm_note_rows(&mut response.items, zh);
        inject_fallback_store_rows(&mut response.items, terms, zh);
        let top_score = response
            .items
            .iter()
            .map(|item| item.score)
            .max()
            .unwrap_or(8_000);
        let open_score = if terms.is_empty() {
            top_score.saturating_add(500).max(9_800)
        } else {
            top_score.saturating_sub(40).max(1_800)
        };
        if !response
            .items
            .iter()
            .any(|item| item.id == OPEN_WINDOW_ITEM_ID)
        {
            let insert_at = if terms.is_empty() {
                0
            } else {
                response.items.len().min(1)
            };
            response
                .items
                .insert(insert_at, build_open_window_item(open_score, zh));
        }
        return response;
    }

    if matches_global_notes_command(query)
        && !response
            .items
            .iter()
            .any(|item| item.id == OPEN_WINDOW_ITEM_ID)
    {
        response.items.insert(0, build_open_window_item(16_500, zh));
    }
    response
}

pub fn execute_launcher_notes_action(
    query: &str,
    item_id: &str,
    action_id: &str,
    payload: &str,
    engine: &SparkEngine,
) -> ActionFeedback {
    let zh = spark_core::is_zh_display_locale();
    let (target, toast) = match action_id {
        NEW_NOTE_ACTION => (
            NotesOpenTarget::NewNote,
            if zh {
                "已打开速记并新建笔记"
            } else {
                "Opened Quick Notes · New Note"
            },
        ),
        DAILY_NOTE_ACTION => (
            NotesOpenTarget::DailyToday,
            if zh {
                "已打开今日速记"
            } else {
                "Opened Today's Daily Note"
            },
        ),
        OPEN_NOTE_ACTION if !payload.trim().is_empty() => (
            NotesOpenTarget::NoteId(payload.trim().to_string()),
            if zh {
                "已在悬浮速记窗口打开"
            } else {
                "Opened in Quick Notes"
            },
        ),
        _ => (
            NotesOpenTarget::Default,
            if zh {
                "已打开速记窗口"
            } else {
                "Opened Quick Notes"
            },
        ),
    };
    engine.record_activation(query, item_id);
    open_notes_with_target(target);
    ActionFeedback::toast(toast)
}

fn build_open_window_item(score: i64, zh: bool) -> SearchItem {
    let (title, subtitle, badge, new_lbl, daily_lbl) = if zh {
        (
            "打开速记窗口",
            "悬浮 Markdown 速记与清单 · 自动保存与 WebDAV 同步",
            "速记窗口",
            "新建笔记",
            "打开今日日记",
        )
    } else {
        (
            "Open Quick Notes",
            "Floating Markdown scratchpad & checklists · Auto-save & WebDAV Sync",
            "Floating Window",
            "New Note",
            "Open Today's Daily Note",
        )
    };
    SearchItem {
        id: OPEN_WINDOW_ITEM_ID.to_string(),
        title: title.to_string(),
        subtitle: subtitle.to_string(),
        kind: ItemKind::SystemCommand,
        icon_key: "file".to_string(),
        path: None,
        preview_text: None,
        badge: Some(badge.to_string()),
        autocomplete: Some("note ".to_string()),
        score,
        primary_action: ItemAction::ExecutePlugin {
            plugin_id: NOTES_HOST_PLUGIN_ID.to_string(),
            action_id: OPEN_WINDOW_ACTION.to_string(),
            payload: String::new(),
        },
        secondary_actions: vec![
            NamedAction {
                id: NEW_NOTE_ACTION.to_string(),
                label: new_lbl.to_string(),
                shortcut_hint: "⌘N".to_string(),
                icon_key: Some("filename".to_string()),
                action: ItemAction::ExecutePlugin {
                    plugin_id: NOTES_HOST_PLUGIN_ID.to_string(),
                    action_id: NEW_NOTE_ACTION.to_string(),
                    payload: String::new(),
                },
            },
            NamedAction {
                id: DAILY_NOTE_ACTION.to_string(),
                label: daily_lbl.to_string(),
                shortcut_hint: "⌘D".to_string(),
                icon_key: Some("file".to_string()),
                action: ItemAction::ExecutePlugin {
                    plugin_id: NOTES_HOST_PLUGIN_ID.to_string(),
                    action_id: DAILY_NOTE_ACTION.to_string(),
                    payload: String::new(),
                },
            },
        ],
        control: None,
    }
}

fn enrich_wasm_note_rows(items: &mut [SearchItem], zh: bool) {
    let label = if zh {
        "在速记窗口中打开"
    } else {
        "Open in Floating Notes"
    };
    for item in items {
        let Some(note_id) = item.id.strip_prefix("quick-notes:note:") else {
            continue;
        };
        if item
            .secondary_actions
            .iter()
            .any(|act| act.id == OPEN_NOTE_ACTION)
        {
            continue;
        }
        item.secondary_actions.insert(
            0,
            NamedAction {
                id: OPEN_NOTE_ACTION.to_string(),
                label: label.to_string(),
                shortcut_hint: "⌘↵".to_string(),
                icon_key: Some("code".to_string()),
                action: ItemAction::ExecutePlugin {
                    plugin_id: NOTES_HOST_PLUGIN_ID.to_string(),
                    action_id: OPEN_NOTE_ACTION.to_string(),
                    payload: note_id.to_string(),
                },
            },
        );
    }
}

/// Ensures `note <query>` surfaces `NotesStore` notes directly even when WASM plugins are absent.
fn inject_fallback_store_rows(items: &mut Vec<SearchItem>, terms: &str, zh: bool) {
    let has_wasm_rows = items.iter().any(|item| item.id.starts_with("quick-notes:"));
    if has_wasm_rows {
        return;
    }
    let (filter_q, tag_q) = if let Some(tag_expr) = terms.strip_prefix('#') {
        let (tag, rest) = tag_expr
            .trim()
            .split_once(char::is_whitespace)
            .map_or((tag_expr.trim(), ""), |(t, r)| (t, r.trim()));
        (
            (!rest.is_empty()).then_some(rest),
            (!tag.is_empty()).then_some(tag),
        )
    } else {
        ((!terms.is_empty()).then_some(terms), None)
    };

    let Ok(notes) = active_notes_store().list_notes(filter_q, tag_q) else {
        return;
    };
    for (idx, summary) in notes.into_iter().take(12).enumerate() {
        let badge = if summary.is_conflict {
            if zh { "冲突副本" } else { "Conflict" }.to_string()
        } else if summary.pinned {
            if zh { "已置顶" } else { "Pinned" }.to_string()
        } else if !summary.tags.is_empty() {
            format!("#{}", summary.tags[0])
        } else {
            "Note".to_string()
        };
        let subtitle = if summary.preview.is_empty() {
            summary.id.clone()
        } else {
            format!("{} · {}", summary.id, summary.preview)
        };
        items.push(SearchItem {
            id: format!("spark-notes:note:{}", summary.id),
            title: summary.title,
            subtitle,
            kind: ItemKind::Plugin,
            icon_key: "file".to_string(),
            path: None,
            preview_text: None,
            badge: Some(badge),
            autocomplete: None,
            score: 6_000_i64.saturating_sub(i64::try_from(idx).unwrap_or(0)),
            primary_action: ItemAction::ExecutePlugin {
                plugin_id: NOTES_HOST_PLUGIN_ID.to_string(),
                action_id: OPEN_NOTE_ACTION.to_string(),
                payload: summary.id,
            },
            secondary_actions: Vec::new(),
            control: None,
        });
    }
}

fn matches_global_notes_command(query: &str) -> bool {
    let trimmed = query.trim().to_lowercase();
    if trimmed.chars().count() < 2 {
        return false;
    }
    matches!(
        trimmed.as_str(),
        "quick notes"
            | "spark notes"
            | "floating notes"
            | "scratchpad"
            | "速记"
            | "便签"
            | "笔记"
            | "spark 速记"
    )
}

fn notes_trigger_badge(keyword: &str, zh: bool) -> TriggerBadge {
    TriggerBadge {
        kind: TriggerKind::Plugin,
        keyword: keyword.to_string(),
        label: if zh { "速记便签" } else { "Quick Notes" }.to_string(),
        icon_key: "file".to_string(),
        accent_hex: "#F59E0B".to_string(),
        placeholder: if zh {
            "搜索笔记、按 #标签 筛选，或回车打开速记窗口"
        } else {
            "Search notes, filter #tag, or press Enter to open floating window"
        }
        .to_string(),
        plugin_id: Some("quick-notes".to_string()),
    }
}
