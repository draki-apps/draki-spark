use crate::model::{ItemAction, ItemKind, PluginTriggerMeta, SearchItem};

const PLUGIN_TRIGGER_EXACT_SCORE: i64 = 15_000;
const PLUGIN_TRIGGER_PREFIX_SCORE: i64 = 11_000;
const PLUGIN_NAME_SCORE: i64 = 2_400;

pub(super) fn plugin_discovery_items(
    triggers: &[PluginTriggerMeta],
    query: &str,
) -> Vec<SearchItem> {
    let needle = query.trim();
    if needle.chars().count() < 2 {
        return Vec::new();
    }
    let needle = needle.to_ascii_lowercase();
    let mut items = Vec::new();
    for meta in triggers {
        let trigger = meta.trigger.trim();
        if trigger.is_empty() {
            continue;
        }
        let trigger_key = trigger.to_ascii_lowercase();
        let name_key = meta.name.to_ascii_lowercase();
        let trigger_exact = trigger_key == needle;
        let trigger_prefix = trigger_key.starts_with(&needle);
        let name_hit = name_key.contains(&needle);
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
    item.id.to_ascii_lowercase().contains("hint")
        && matches!(
            item.primary_action,
            ItemAction::CopyText { .. } | ItemAction::CompleteQuery { .. }
        )
}
