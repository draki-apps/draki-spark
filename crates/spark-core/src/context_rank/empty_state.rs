use std::collections::HashSet;

use super::SummonContext;
use super::rank::cmp_ranked_items;
use crate::model::{ItemAction, ItemKind, PluginTriggerMeta, SearchItem};

const SCORE_CLIPBOARD_FOCUSED: i64 = 20_000;
const SCORE_SNIPPETS_FOCUSED: i64 = 19_000;
const SCORE_AI: i64 = 18_000;
const SCORE_WEB: i64 = 17_000;
const SCORE_FILES: i64 = 16_000;
const SCORE_CLIPBOARD: i64 = 15_000;
const SCORE_SNIPPETS: i64 = 14_000;
const SCORE_PLUGIN_BASE: i64 = 13_000;
const SCORE_PLUGIN_STEP: i64 = 10;

const BADGE_DRILL: &str = "→";
const BADGE_PASTE: &str = "→ Paste";
const OPEN_HINT: &str = "Press → or Enter to open";

/// Lightweight drill-down rows for an empty query. Performs no I/O.
///
/// When the summon happened inside a text field and clipboard is enabled, Clipboard History
/// is row 1 (`score = 20_000`, badge `→ Paste`) and Snippets, if enabled, is row 2
/// (`score = 19_000`). Otherwise the core triggers lead: AI Chat, Web Search, Browse Files
/// (only when `files_enabled`), then Clipboard History and each enabled plugin trigger.
pub fn build_lazy_empty_state_items(
    ctx: &SummonContext,
    enabled_triggers: &[PluginTriggerMeta],
    clipboard_enabled: bool,
    snippets_enabled: bool,
    files_enabled: bool,
) -> Vec<SearchItem> {
    let mut items = Vec::new();
    let mut seen = HashSet::new();
    let paste_priority = ctx.focused_in_text_input && clipboard_enabled;

    if paste_priority {
        push_builtin(
            &mut items,
            &mut seen,
            BuiltinDrill {
                id: "empty:cb",
                title: "Clipboard History",
                kind: ItemKind::Clipboard,
                icon_key: "clipboard",
                keyword_label: "cb",
                score: SCORE_CLIPBOARD_FOCUSED,
                badge: BADGE_PASTE,
                trigger: "cb",
            },
        );
    }
    if ctx.focused_in_text_input && snippets_enabled {
        push_builtin(&mut items, &mut seen, snippets_row(SCORE_SNIPPETS_FOCUSED));
    }

    push_builtin(
        &mut items,
        &mut seen,
        BuiltinDrill {
            id: "empty:gpt",
            title: "AI Chat",
            kind: ItemKind::SystemCommand,
            icon_key: "sparkles",
            keyword_label: "gpt",
            score: SCORE_AI,
            badge: BADGE_DRILL,
            trigger: "gpt",
        },
    );
    push_builtin(
        &mut items,
        &mut seen,
        BuiltinDrill {
            id: "empty:gg",
            title: "Web Search",
            kind: ItemKind::WebSearch,
            icon_key: "search",
            keyword_label: "gg / ddg",
            score: SCORE_WEB,
            badge: BADGE_DRILL,
            trigger: "gg",
        },
    );
    if files_enabled {
        push_builtin(
            &mut items,
            &mut seen,
            BuiltinDrill {
                id: "empty:files",
                title: "Browse Files",
                kind: ItemKind::Directory,
                icon_key: "folder",
                keyword_label: "~",
                score: SCORE_FILES,
                badge: BADGE_DRILL,
                trigger: "~",
            },
        );
    }

    if clipboard_enabled && !paste_priority {
        push_builtin(
            &mut items,
            &mut seen,
            BuiltinDrill {
                id: "empty:cb",
                title: "Clipboard History",
                kind: ItemKind::Clipboard,
                icon_key: "clipboard",
                keyword_label: "cb",
                score: SCORE_CLIPBOARD,
                badge: BADGE_DRILL,
                trigger: "cb",
            },
        );
    }
    if snippets_enabled && !ctx.focused_in_text_input {
        push_builtin(&mut items, &mut seen, snippets_row(SCORE_SNIPPETS));
    }

    let mut seen_plugins = HashSet::new();
    seen_plugins.insert("ai".to_string());
    if snippets_enabled {
        seen_plugins.insert("snippets".to_string());
    }

    let mut plugin_score = SCORE_PLUGIN_BASE;
    for meta in enabled_triggers {
        let trigger = meta.trigger.trim();
        if trigger.is_empty() {
            continue;
        }
        let plugin_key = meta.plugin_id.trim().to_ascii_lowercase();
        if !plugin_key.is_empty() && !seen_plugins.insert(plugin_key) {
            continue;
        }
        let key = normalize_trigger_key(trigger);
        if key.is_empty() || !seen.insert(key) {
            continue;
        }
        let query = format!("{trigger} ");
        items.push(SearchItem {
            id: format!("empty:plugin:{}", meta.plugin_id),
            title: meta.name.clone(),
            subtitle: format!("{trigger} · {OPEN_HINT}"),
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

    items.sort_by(cmp_ranked_items);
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
}

fn snippets_row(score: i64) -> BuiltinDrill {
    BuiltinDrill {
        id: "empty:snip",
        title: "Snippets",
        kind: ItemKind::Plugin,
        icon_key: "snippet",
        keyword_label: "snip",
        score,
        badge: BADGE_DRILL,
        trigger: "snip",
    }
}

fn push_builtin(items: &mut Vec<SearchItem>, seen: &mut HashSet<String>, row: BuiltinDrill) {
    let key = normalize_trigger_key(row.trigger);
    if key.is_empty() || !seen.insert(key) {
        return;
    }
    let query = format!("{} ", row.trigger);
    items.push(SearchItem {
        id: row.id.to_string(),
        title: row.title.to_string(),
        subtitle: format!("{} · {OPEN_HINT}", row.keyword_label),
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

fn normalize_trigger_key(trigger: &str) -> String {
    trigger.trim().to_ascii_lowercase()
}

#[cfg(test)]
mod tests {
    use super::super::SummonContext;
    use super::{OPEN_HINT, build_lazy_empty_state_items};
    use crate::model::{ItemAction, ItemKind, PluginTriggerMeta, SearchItem};

    fn plugin_meta(id: &str, name: &str, trigger: &str) -> PluginTriggerMeta {
        PluginTriggerMeta {
            plugin_id: id.to_string(),
            name: name.to_string(),
            trigger: trigger.to_string(),
            icon_key: format!("icon-{id}"),
            accent_hex: "#336699".to_string(),
            placeholder: "Search".to_string(),
            debounce_ms: 40,
        }
    }

    fn query_of(item: &SearchItem) -> &str {
        match &item.primary_action {
            ItemAction::CompleteQuery { query } => query,
            other => panic!("expected CompleteQuery, got {other:?}"),
        }
    }

    #[test]
    fn focused_text_input_puts_clipboard_then_snippets_first() {
        let ctx = SummonContext {
            focused_in_text_input: true,
            frontmost_app: Some("Notes".to_string()),
            ..SummonContext::default()
        };
        let triggers = vec![
            plugin_meta("github", "GitHub", "gh"),
            plugin_meta("clip-dup", "Clip Dup", "cb"),
        ];
        let items = build_lazy_empty_state_items(&ctx, &triggers, true, true, true);

        assert_eq!(items[0].title, "Clipboard History");
        assert_eq!(items[0].score, 20_000);
        assert_eq!(items[0].badge.as_deref(), Some("→ Paste"));
        assert_eq!(items[0].autocomplete.as_deref(), Some("cb "));
        assert_eq!(query_of(&items[0]), "cb ");
        assert_eq!(items[0].kind, ItemKind::Clipboard);
        assert!(items[0].subtitle.contains(OPEN_HINT));

        assert_eq!(items[1].title, "Snippets");
        assert_eq!(items[1].score, 19_000);
        assert_eq!(items[1].badge.as_deref(), Some("→"));
        assert_eq!(query_of(&items[1]), "snip ");
        assert_eq!(items[1].autocomplete.as_deref(), Some("snip "));

        let titles: Vec<_> = items.iter().map(|item| item.title.as_str()).collect();
        assert!(titles.iter().position(|title| *title == "AI Chat").unwrap() > 1);
        assert!(titles.contains(&"Web Search"));
        assert!(titles.contains(&"Browse Files"));
        assert!(titles.contains(&"GitHub"));
        assert!(!titles.contains(&"Clip Dup"));
        let github = items.iter().find(|item| item.title == "GitHub").unwrap();
        assert_eq!(query_of(github), "gh ");
        assert_eq!(github.autocomplete.as_deref(), Some("gh "));
        assert_eq!(github.icon_key, "icon-github");
        assert!(items.iter().all(|item| item.subtitle.contains(OPEN_HINT)));
        assert!(items.windows(2).all(|pair| pair[0].score >= pair[1].score));
    }

    #[test]
    fn unfocused_empty_state_ranks_core_triggers_then_plugins() {
        let ctx = SummonContext {
            focused_in_text_input: false,
            frontmost_app: Some("Finder".to_string()),
            ..SummonContext::default()
        };
        let triggers = vec![plugin_meta("github", "GitHub", "gh")];
        let items = build_lazy_empty_state_items(&ctx, &triggers, true, false, true);
        let titles: Vec<_> = items.iter().map(|item| item.title.as_str()).collect();
        assert_eq!(
            titles,
            vec![
                "AI Chat",
                "Web Search",
                "Browse Files",
                "Clipboard History",
                "GitHub",
            ]
        );
        assert_eq!(query_of(&items[0]), "gpt ");
        assert_eq!(query_of(&items[1]), "gg ");
        assert!(items[1].subtitle.contains("gg / ddg"));
        assert_eq!(query_of(&items[2]), "~ ");
        assert_eq!(query_of(&items[3]), "cb ");
        assert_eq!(items[3].badge.as_deref(), Some("→"));
        assert_ne!(items[3].score, 20_000);
        assert!(items[3].score < items[2].score);
        assert_eq!(query_of(&items[4]), "gh ");
        assert!(items.iter().all(|item| item.score > 0));

        let without_clipboard = build_lazy_empty_state_items(&ctx, &triggers, false, true, true);
        let titles: Vec<_> = without_clipboard
            .iter()
            .map(|item| item.title.as_str())
            .collect();
        assert_eq!(
            titles,
            vec![
                "AI Chat",
                "Web Search",
                "Browse Files",
                "Snippets",
                "GitHub"
            ]
        );
        assert!(
            without_clipboard
                .iter()
                .all(|item| item.title != "Clipboard History")
        );
    }

    #[test]
    fn focused_without_clipboard_does_not_invent_a_paste_row() {
        let ctx = SummonContext {
            focused_in_text_input: true,
            frontmost_app: None,
            ..SummonContext::default()
        };
        let items = build_lazy_empty_state_items(&ctx, &[], false, true, true);
        assert_eq!(items[0].title, "Snippets");
        assert_eq!(items[0].score, 19_000);
        assert!(items.iter().all(|item| item.title != "Clipboard History"));
        assert!(
            items
                .iter()
                .all(|item| item.badge.as_deref() != Some("→ Paste"))
        );
    }

    #[test]
    fn disabled_files_omits_the_browse_files_row() {
        let ctx = SummonContext::default();
        let items = build_lazy_empty_state_items(&ctx, &[], true, true, false);
        let titles: Vec<_> = items.iter().map(|item| item.title.as_str()).collect();
        assert_eq!(
            titles,
            vec!["AI Chat", "Web Search", "Clipboard History", "Snippets"]
        );
        assert!(items.iter().all(|item| item.id != "empty:files"));
    }
}
