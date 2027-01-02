use super::{MAX_LOCAL_QUERY_BYTES, clamp_query_utf8};
use crate::model::{ItemAction, ItemKind, PluginTriggerMeta, SearchItem};

const PLUGIN_TRIGGER_EXACT_SCORE: i64 = 15_000;
const PLUGIN_TRIGGER_PREFIX_SCORE: i64 = 11_000;
const PLUGIN_NAME_SCORE: i64 = 2_400;

#[inline]
fn starts_with_ignore_ascii_case(haystack: &str, needle: &str) -> bool {
    haystack.len() >= needle.len()
        && haystack.as_bytes()[..needle.len()].eq_ignore_ascii_case(needle.as_bytes())
}

#[inline]
fn contains_ignore_ascii_case(haystack: &str, needle: &str) -> bool {
    let hb = haystack.as_bytes();
    let nb = needle.as_bytes();
    if nb.is_empty() {
        return true;
    }
    if hb.len() < nb.len() {
        return false;
    }
    hb.windows(nb.len()).any(|w| w.eq_ignore_ascii_case(nb))
}

pub(super) fn plugin_discovery_items(
    triggers: &[PluginTriggerMeta],
    query: &str,
) -> Vec<SearchItem> {
    let needle = clamp_query_utf8(query.trim(), MAX_LOCAL_QUERY_BYTES).trim();
    if needle.chars().count() < 2 {
        return Vec::new();
    }
    let mut items = Vec::new();
    for meta in triggers {
        let trigger = meta.trigger.trim();
        if trigger.is_empty() {
            continue;
        }
        let trigger_exact = trigger.eq_ignore_ascii_case(needle);
        let trigger_prefix = trigger_exact || starts_with_ignore_ascii_case(trigger, needle);
        let name_hit = !trigger_prefix && contains_ignore_ascii_case(&meta.name, needle);
        if !trigger_prefix && !name_hit {
            continue;
        }
        let score = if trigger_exact {
            PLUGIN_TRIGGER_EXACT_SCORE
        } else if trigger_prefix {
            PLUGIN_TRIGGER_PREFIX_SCORE
        } else {
            PLUGIN_NAME_SCORE
        };
        let completed = format!("{trigger} ");
        items.push(SearchItem {
            id: format!("plugin-entry:{}", meta.plugin_id),
            title: meta.name.clone(),
            subtitle: format!("Type `{trigger} ` · {}", meta.placeholder),
            kind: ItemKind::Plugin,
            icon_key: meta.icon_key.clone(),
            path: None,
            preview_text: None,
            badge: Some(trigger.to_string()),
            autocomplete: Some(completed.clone()),
            score,
            primary_action: ItemAction::CompleteQuery { query: completed },
            secondary_actions: Vec::new(),
            control: None,
        });
    }
    items
}

pub(super) fn ensure_bare_trigger_completes(items: &mut Vec<SearchItem>, trigger: &str) {
    let trigger = trigger.trim();
    if trigger.is_empty() {
        return;
    }
    let query = format!("{trigger} ");
    if items.is_empty() {
        items.push(SearchItem {
            id: format!("plugin-entry:{trigger}"),
            title: trigger.to_string(),
            subtitle: format!("Type `{query}`"),
            kind: ItemKind::Plugin,
            icon_key: "plugin".to_string(),
            path: None,
            preview_text: None,
            badge: Some(trigger.to_string()),
            autocomplete: Some(query.clone()),
            score: 1,
            primary_action: ItemAction::CompleteQuery { query },
            secondary_actions: Vec::new(),
            control: None,
        });
        return;
    }
    if !items.iter().all(is_usage_hint) {
        return;
    }
    for item in items {
        item.primary_action = ItemAction::CompleteQuery {
            query: query.clone(),
        };
        item.autocomplete = Some(query.clone());
        if item.badge.is_none() {
            item.badge = Some(trigger.to_string());
        }
    }
}

fn is_usage_hint(item: &SearchItem) -> bool {
    contains_ignore_ascii_case(&item.id, "hint")
        && matches!(
            item.primary_action,
            ItemAction::CopyText { .. } | ItemAction::CompleteQuery { .. }
        )
}
