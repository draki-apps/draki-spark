use std::collections::HashSet;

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

/// Lightweight drill-down rows for an empty query. Performs no I/O.
pub fn build_lazy_empty_state_items(
    ctx: &SummonContext,
    enabled_triggers: &[PluginTriggerMeta],
    clipboard_enabled: bool,
    snippets_enabled: bool,
    files_enabled: bool,
    frecency_items: &[SearchItem],
) -> Vec<SearchItem> {
    let mut items = Vec::new();
    let mut seen = HashSet::new();
    let mut seen_ids = HashSet::new();
    let paste_priority = ctx.focused_in_text_input && clipboard_enabled;

    if paste_priority {
        push_builtin(&mut items, &mut seen, &mut seen_ids, ROW_CB_FOCUSED);
    }
    if ctx.focused_in_text_input && snippets_enabled {
        push_builtin(&mut items, &mut seen, &mut seen_ids, ROW_SNIP_FOCUSED);
    }

    let mut frecency_count = 0_usize;
    for candidate in frecency_items {
        if frecency_count >= MAX_FRECENCY_ITEMS {
            break;
        }
        if candidate.id.is_empty() || !seen_ids.insert(candidate.id.clone()) {
            continue;
        }
        let mut item = candidate.clone();
        let step = i64::try_from(frecency_count).unwrap_or(0) * SCORE_FRECENCY_STEP;
        item.score = SCORE_FRECENCY_BASE.saturating_sub(step);
        items.push(item);
        frecency_count += 1;
    }

    push_builtin(&mut items, &mut seen, &mut seen_ids, ROW_AI);
    push_builtin(&mut items, &mut seen, &mut seen_ids, ROW_WEB);
    if files_enabled {
        push_builtin(&mut items, &mut seen, &mut seen_ids, ROW_FILES);
    }
    if clipboard_enabled && !paste_priority {
        push_builtin(&mut items, &mut seen, &mut seen_ids, ROW_CB_DEFAULT);
    }
    if snippets_enabled && !ctx.focused_in_text_input {
        push_builtin(&mut items, &mut seen, &mut seen_ids, ROW_SNIP_DEFAULT);
    }

    let mut seen_plugins = HashSet::from(["ai".to_string()]);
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
        let key = trigger.to_ascii_lowercase();
        let row_id = format!("empty:plugin:{}", meta.plugin_id);
        if key.is_empty() || !seen.insert(key) || !seen_ids.insert(row_id.clone()) {
            continue;
        }
        let query = format!("{trigger} ");
        let placeholder = meta.placeholder.trim();
        let subtitle = if placeholder.is_empty() {
            trigger.to_string()
        } else {
            format!("{trigger} · {placeholder}")
        };
        items.push(SearchItem {
            id: row_id,
            title: meta.name.clone(),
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

fn push_builtin(
    items: &mut Vec<SearchItem>,
    seen: &mut HashSet<String>,
    seen_ids: &mut HashSet<String>,
    row: BuiltinDrill,
) {
    let key = row.trigger.trim().to_ascii_lowercase();
    if key.is_empty() || !seen.insert(key) || !seen_ids.insert(row.id.to_string()) {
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
mod tests {
    use super::super::SummonContext;
    use super::build_lazy_empty_state_items;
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

    fn frecency_app(id: &str, title: &str) -> SearchItem {
        let path = format!("/Applications/{title}.app");
        SearchItem {
            id: id.to_string(),
            title: title.to_string(),
            subtitle: path.clone(),
            kind: ItemKind::Application,
            icon_key: "app".to_string(),
            path: Some(path.clone()),
            preview_text: None,
            badge: None,
            autocomplete: Some(title.to_string()),
            score: 1,
            primary_action: ItemAction::OpenPath { path },
            secondary_actions: Vec::new(),
            control: None,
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
        let items = build_lazy_empty_state_items(&ctx, &triggers, true, true, true, &[]);
        assert_eq!(items[0].title, "Clipboard History");
        assert_eq!(items[0].score, 20_000);
        assert_eq!(items[0].badge.as_deref(), Some("→ Paste"));
        assert_eq!(query_of(&items[0]), "cb ");
        assert_eq!(items[0].kind, ItemKind::Clipboard);
        assert_eq!(items[1].title, "Snippets");
        assert_eq!(items[1].score, 19_000);
        assert_eq!(query_of(&items[1]), "snip ");
        assert!(items.iter().all(|item| item.title != "Clip Dup"));
        assert!(
            items
                .iter()
                .all(|item| !item.subtitle.contains("Press → or Enter to open"))
        );
        assert!(items.windows(2).all(|pair| pair[0].score >= pair[1].score));
    }

    #[test]
    fn unfocused_empty_state_uses_slash_browse_files_and_surfaces_top_four_frecency() {
        let ctx = SummonContext::default();
        let triggers = vec![plugin_meta("github", "GitHub", "gh")];
        let items = build_lazy_empty_state_items(&ctx, &triggers, true, false, true, &[]);
        let titles: Vec<_> = items.iter().map(|item| item.title.as_str()).collect();
        assert_eq!(
            titles,
            vec![
                "AI Chat",
                "Web Search",
                "Browse Files",
                "Clipboard History",
                "GitHub"
            ]
        );
        assert_eq!(query_of(&items[2]), "~/");
        assert_eq!(items[2].autocomplete.as_deref(), Some("~/"));
        assert_eq!(items[2].subtitle, "~/");

        let recents = vec![
            frecency_app("app:1", "iTerm2"),
            frecency_app("app:2", "WeChat"),
            frecency_app("app:3", "Safari"),
            frecency_app("app:4", "OneNote"),
            frecency_app("app:5", "DroppedFifth"),
        ];
        let with_recents =
            build_lazy_empty_state_items(&ctx, &triggers, true, false, true, &recents);
        let top_titles: Vec<_> = with_recents
            .iter()
            .take(5)
            .map(|item| item.title.as_str())
            .collect();
        assert_eq!(
            top_titles,
            vec!["iTerm2", "WeChat", "Safari", "OneNote", "AI Chat"]
        );
        assert!(with_recents.iter().all(|item| item.title != "DroppedFifth"));
    }

    #[test]
    fn focused_without_clipboard_and_disabled_files_behave_cleanly() {
        let focused = SummonContext {
            focused_in_text_input: true,
            ..SummonContext::default()
        };
        let items = build_lazy_empty_state_items(&focused, &[], false, true, true, &[]);
        assert_eq!(items[0].title, "Snippets");
        assert!(items.iter().all(|item| item.title != "Clipboard History"));
        let no_files =
            build_lazy_empty_state_items(&SummonContext::default(), &[], true, true, false, &[]);
        assert!(no_files.iter().all(|item| item.id != "empty:files"));
    }
}
