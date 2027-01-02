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
        _ => "",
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
    let with_recents = build_lazy_empty_state_items(&ctx, &triggers, true, false, true, &recents);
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
fn focused_without_clipboard_disabled_files_and_cjk_or_blank_triggers_behave_cleanly() {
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

    let edge_triggers = vec![
        plugin_meta("  ", "  ", "笔记"),
        plugin_meta("", "日程", "cal"),
        plugin_meta("UPPER_ID", "Upper", "GH"),
        plugin_meta("upper_id", "Duplicate Case", "gh2"),
        plugin_meta("empty-trig", "Ignored", "   "),
    ];
    let edge_items = build_lazy_empty_state_items(
        &SummonContext::default(),
        &edge_triggers,
        false,
        false,
        false,
        &[],
    );
    let titles: Vec<_> = edge_items.iter().map(|it| it.title.as_str()).collect();
    assert_eq!(
        titles,
        vec!["AI Chat", "Web Search", "笔记", "日程", "Upper"]
    );
}
