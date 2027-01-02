use super::SummonContext;
use super::rank::sort_ranked_items;
use crate::model::{ItemAction, ItemKind, PluginTriggerMeta, SearchItem};

const SCORE_CLIPBOARD_FOCUSED: i64 = 20_000;
const SCORE_SNIPPETS_FOCUSED: i64 = 19_000;
const SCORE_FRECENCY_BASE: i64 = 18_800;
const SCORE_FRECENCY_STEP: i64 = 100;
const MAX_FRECENCY_ITEMS: usize = 4;
const SCORE_AI: i64 = 18_000;
const SCORE_WEB: i64 = 17_000;
const SCORE_FILES: i64 = 16_000;
const SCORE_CLIPBOARD: i64 = 15_000;
const SCORE_SNIPPETS: i64 = 14_000;
const SCORE_PLUGIN_BASE: i64 = 13_000;
const SCORE_PLUGIN_STEP: i64 = 10;

const BADGE_DRILL: &str = "→";
const BADGE_PASTE: &str = "→ Paste";

const ROW_CB_FOCUSED: BuiltinDrill = BuiltinDrill {
    id: "empty:cb",
    title: "Clipboard History",
    kind: ItemKind::Clipboard,
    icon_key: "clipboard",
    keyword_label: "cb",
    score: SCORE_CLIPBOARD_FOCUSED,
    badge: BADGE_PASTE,
    trigger: "cb",
    completion: "cb ",
};
const ROW_CB_DEFAULT: BuiltinDrill = BuiltinDrill {
    score: SCORE_CLIPBOARD,
    badge: BADGE_DRILL,
    ..ROW_CB_FOCUSED
};
const ROW_SNIP_FOCUSED: BuiltinDrill = BuiltinDrill {
    id: "empty:snip",
    title: "Snippets",
    kind: ItemKind::Plugin,
    icon_key: "snippet",
    keyword_label: "snip",
    score: SCORE_SNIPPETS_FOCUSED,
    badge: BADGE_DRILL,
    trigger: "snip",
    completion: "snip ",
};
const ROW_SNIP_DEFAULT: BuiltinDrill = BuiltinDrill {
    score: SCORE_SNIPPETS,
    ..ROW_SNIP_FOCUSED
};
const ROW_AI: BuiltinDrill = BuiltinDrill {
    id: "empty:gpt",
    title: "AI Chat",
    kind: ItemKind::SystemCommand,
    icon_key: "sparkles",
    keyword_label: "gpt",
    score: SCORE_AI,
    badge: BADGE_DRILL,
    trigger: "gpt",
    completion: "gpt ",
};
const ROW_WEB: BuiltinDrill = BuiltinDrill {
    id: "empty:gg",
    title: "Web Search",
    kind: ItemKind::WebSearch,
    icon_key: "search",
    keyword_label: "gg / ddg",
    score: SCORE_WEB,
    badge: BADGE_DRILL,
    trigger: "gg",
    completion: "gg ",
};
const ROW_FILES: BuiltinDrill = BuiltinDrill {
    id: "empty:files",
    title: "Browse Files",
    kind: ItemKind::Directory,
    icon_key: "folder",
    keyword_label: "~/",
    score: SCORE_FILES,
    badge: BADGE_DRILL,
    trigger: "~",
    completion: "~/",
};

#[inline]
fn ascii_case_fold_eq(left: &str, right: &str) -> bool {
    left == right || left.eq_ignore_ascii_case(right)
}

#[inline]
fn insert_unique_ci<'a>(seen: &mut Vec<&'a str>, token: &'a str) -> bool {
    if seen
        .iter()
        .any(|&existing| ascii_case_fold_eq(existing, token))
    {
        false
    } else {
        seen.push(token);
        true
    }
}

/// Lightweight drill-down rows for an empty query. Performs no I/O and avoids
/// per-summon `HashSet` and intermediate lowercase `String` allocations.
pub fn build_lazy_empty_state_items(
    ctx: &SummonContext,
    enabled_triggers: &[PluginTriggerMeta],
    clipboard_enabled: bool,
    snippets_enabled: bool,
    files_enabled: bool,
    frecency_items: &[SearchItem],
) -> Vec<SearchItem> {
    let cap = 7 + frecency_items.len().min(MAX_FRECENCY_ITEMS) + enabled_triggers.len();
    let mut items: Vec<SearchItem> = Vec::with_capacity(cap);
    let mut seen_triggers: Vec<&str> = Vec::with_capacity(cap);
    let paste_priority = ctx.focused_in_text_input && clipboard_enabled;

    if paste_priority {
        push_builtin(&mut items, &mut seen_triggers, ROW_CB_FOCUSED);
    }
    if ctx.focused_in_text_input && snippets_enabled {
        push_builtin(&mut items, &mut seen_triggers, ROW_SNIP_FOCUSED);
    }

    let mut frecency_count = 0_usize;
    for candidate in frecency_items {
        if frecency_count >= MAX_FRECENCY_ITEMS {
            break;
        }
        if candidate.id.is_empty() || items.iter().any(|existing| existing.id == candidate.id) {
            continue;
        }
        let mut item = candidate.clone();
        let step = i64::try_from(frecency_count).unwrap_or(0) * SCORE_FRECENCY_STEP;
        item.score = SCORE_FRECENCY_BASE.saturating_sub(step);
        items.push(item);
        frecency_count += 1;
    }

    push_builtin(&mut items, &mut seen_triggers, ROW_AI);
    push_builtin(&mut items, &mut seen_triggers, ROW_WEB);
    if files_enabled {
        push_builtin(&mut items, &mut seen_triggers, ROW_FILES);
    }
    if clipboard_enabled && !paste_priority {
        push_builtin(&mut items, &mut seen_triggers, ROW_CB_DEFAULT);
    }
    if snippets_enabled && !ctx.focused_in_text_input {
        push_builtin(&mut items, &mut seen_triggers, ROW_SNIP_DEFAULT);
    }

    let mut seen_plugins: Vec<&str> = Vec::with_capacity(enabled_triggers.len() + 2);
    seen_plugins.push("ai");
    if snippets_enabled {
        seen_plugins.push("snippets");
    }

    let mut plugin_score = SCORE_PLUGIN_BASE;
    for meta in enabled_triggers {
        let trigger = meta.trigger.trim();
        if trigger.is_empty() {
            continue;
        }
        let raw_plugin_id = meta.plugin_id.trim();
        if !raw_plugin_id.is_empty() && !insert_unique_ci(&mut seen_plugins, raw_plugin_id) {
            continue;
        }
        if !insert_unique_ci(&mut seen_triggers, trigger) {
            continue;
        }
        let lower_trigger;
        let id_suffix = if raw_plugin_id.is_empty() {
            if trigger.bytes().any(|b| b.is_ascii_uppercase()) {
                lower_trigger = trigger.to_ascii_lowercase();
                lower_trigger.as_str()
            } else {
                trigger
            }
        } else {
            raw_plugin_id
        };
        let row_id = format!("empty:plugin:{id_suffix}");
        if items.iter().any(|existing| existing.id == row_id) {
            continue;
        }
        let query = format!("{trigger} ");
        let placeholder = meta.placeholder.trim();
        let subtitle = if placeholder.is_empty() {
            trigger.to_string()
        } else {
            format!("{trigger} · {placeholder}")
        };
        let display_name = meta.name.trim();
        let title = if display_name.is_empty() {
            trigger.to_string()
        } else {
            meta.name.clone()
        };
        items.push(SearchItem {
            id: row_id,
            title,
            subtitle,
            kind: ItemKind::Plugin,
            icon_key: meta.icon_key.clone(),
            path: None,
            preview_text: None,
            badge: Some(BADGE_DRILL.to_string()),
            autocomplete: Some(query.clone()),
            score: plugin_score,
            primary_action: ItemAction::CompleteQuery { query },
            secondary_actions: Vec::new(),
            control: None,
        });
        plugin_score = plugin_score.saturating_sub(SCORE_PLUGIN_STEP);
    }

    sort_ranked_items(&mut items);
    items
}

struct BuiltinDrill {
    id: &'static str,
    title: &'static str,
    kind: ItemKind,
    icon_key: &'static str,
    keyword_label: &'static str,
    score: i64,
    badge: &'static str,
    trigger: &'static str,
    completion: &'static str,
}

fn push_builtin(items: &mut Vec<SearchItem>, seen_triggers: &mut Vec<&str>, row: BuiltinDrill) {
    let trigger = row.trigger.trim();
    if trigger.is_empty()
        || !insert_unique_ci(seen_triggers, trigger)
        || items.iter().any(|existing| existing.id == row.id)
    {
        return;
    }
    let query = row.completion.to_string();
    items.push(SearchItem {
        id: row.id.to_string(),
        title: row.title.to_string(),
        subtitle: row.keyword_label.to_string(),
        kind: row.kind,
        icon_key: row.icon_key.to_string(),
        path: None,
        preview_text: None,
        badge: Some(row.badge.to_string()),
        autocomplete: Some(query.clone()),
        score: row.score,
        primary_action: ItemAction::CompleteQuery { query },
        secondary_actions: Vec::new(),
        control: None,
    });
}

#[cfg(test)]
#[path = "empty_state_tests.rs"]
mod tests;
