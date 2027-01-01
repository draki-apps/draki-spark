use std::sync::Arc;

use super::SparkEngine;
use super::route::is_web_kind;
use super::test_support::{StaticPlugin, empty_engine, sample_item, trigger};
use crate::apps::{AppEntry, AppIndex};
use crate::clipboard::ClipboardStore;
use crate::model::{
    DummyPluginProvider, ItemAction, ItemKind, PluginTriggerMeta, SearchItem, TriggerKind,
};
use crate::web_search::WebSearchRegistry;

#[test]
fn parse_query_prefers_builtin_and_plugin_triggers() {
    let engine = empty_engine(Arc::new(StaticPlugin {
        triggers: vec![trigger("github", "gh")],
        items: Vec::new(),
    }));
    let (context, badge) = engine.parse_query("  ~/Documents  ", 4, 6);
    assert_eq!(context.generation, 4);
    assert_eq!(context.limit, 6);
    assert_eq!(context.trigger.as_deref(), Some("~"));
    assert_eq!(context.terms, "~/Documents");
    assert_eq!(context.raw_query, "  ~/Documents  ");
    assert_eq!(badge.unwrap().kind, TriggerKind::Files);

    let (context, badge) = engine.parse_query("cb Hello", 1, 5);
    assert_eq!(context.trigger.as_deref(), Some("cb"));
    assert_eq!(context.terms, "Hello");
    assert_eq!(badge.unwrap().kind, TriggerKind::Clipboard);

    let (context, badge) = engine.parse_query("f report.pdf", 1, 5);
    assert_eq!(context.trigger.as_deref(), Some("f"));
    assert_eq!(context.terms, "report.pdf");
    assert_eq!(badge.unwrap().kind, TriggerKind::Files);

    let (context, badge) = engine.parse_query("gh tokio", 1, 5);
    assert_eq!(context.trigger.as_deref(), Some("gh"));
    assert_eq!(context.terms, "tokio");
    assert_eq!(badge.unwrap().kind, TriggerKind::Plugin);

    let (_, badge) = engine.parse_query("gg rust", 1, 5);
    let badge = badge.expect("google trigger");
    assert!(is_web_kind(badge.kind));
    assert_ne!(badge.kind, TriggerKind::Plugin);

    let (context, badge) = engine.parse_query("firefox", 1, 5);
    assert!(context.trigger.is_none());
    assert!(badge.is_none());
    assert_eq!(context.terms, "firefox");

    let (context, badge) = engine.parse_query("f", 1, 5);
    assert!(context.trigger.is_none());
    assert!(badge.is_none());
}

#[tokio::test]
async fn clipboard_trigger_returns_only_clipboard_items() -> anyhow::Result<()> {
    let clipboard = Arc::new(ClipboardStore::open_in_memory()?);
    assert!(clipboard.record("1 + 1", Some("Notes"))?);
    let engine = SparkEngine::with_apps(
        AppIndex::from_entries(Vec::<AppEntry>::new()),
        Arc::clone(&clipboard),
        Arc::new(DummyPluginProvider),
    );
    let response = engine.search("cb 1 + 1", 10).await;
    assert_eq!(response.trigger_badge.unwrap().kind, TriggerKind::Clipboard);
    assert!(!response.items.is_empty());
    assert!(
        response
            .items
            .iter()
            .all(|item| item.kind == ItemKind::Clipboard)
    );
    assert_eq!(response.items[0].preview_text.as_deref(), Some("1 + 1"));
    assert!(std::ptr::eq(
        engine.clipboard().as_ref(),
        clipboard.as_ref()
    ));
    Ok(())
}

#[tokio::test]
async fn plugin_trigger_keeps_web_instant_result_and_live_items() {
    let engine = empty_engine(Arc::new(StaticPlugin {
        triggers: vec![trigger("github", "gh")],
        items: vec![sample_item("plugin:gh:tokio", 80)],
    }));
    let registry = WebSearchRegistry::with_defaults();
    let response = engine.search("gh tokio", 10).await;
    assert_eq!(response.trigger_badge.unwrap().kind, TriggerKind::Plugin);
    assert!(
        response
            .items
            .iter()
            .any(|item| item.id == "plugin:gh:tokio")
    );
    let (_, instant) = registry
        .match_trigger("gh tokio")
        .expect("default registry must match gh trigger");
    assert!(response.items.iter().any(|item| item.id == instant.id));
    assert_eq!(engine.plugin_triggers()[0].trigger, "gh");
}

#[tokio::test]
async fn ranks_dedupes_and_truncates_provider_items() {
    let engine = empty_engine(Arc::new(StaticPlugin {
        triggers: vec![trigger("plug", "plug")],
        items: vec![
            sample_item("dup", 1),
            sample_item("dup", 9),
            sample_item("other", 4),
        ],
    }));
    let response = engine.search("plug values", 2).await;
    assert_eq!(response.items.len(), 2);
    assert_eq!(response.items[0].id, "dup");
    assert_eq!(response.items[0].score, 9);
    assert_eq!(response.items[1].id, "other");
}

#[tokio::test]
async fn global_query_keeps_calculator_and_web_fallback() {
    let engine = empty_engine(Arc::new(DummyPluginProvider));
    let response = engine.search("1 + 1", 100).await;
    assert!(response.trigger_badge.is_none());
    let expected = engine
        .calculator
        .evaluate("1 + 1")
        .expect("calculator must evaluate 1 + 1");
    assert!(
        response
            .items
            .iter()
            .any(|item| item.id == expected.id && item.title == "2"),
        "calculator result missing"
    );

    let fallback_ids: Vec<String> = engine
        .web_search
        .fallback_items("§")
        .into_iter()
        .map(|item| item.id)
        .collect();
    assert!(!fallback_ids.is_empty());
    let response = engine.search("§", 20).await;
    let actual_ids: Vec<String> = response.items.iter().map(|item| item.id.clone()).collect();
    assert_eq!(actual_ids, fallback_ids);
}

#[tokio::test]
async fn record_activation_latches_triggered_and_global_queries() {
    let engine = empty_engine(Arc::new(StaticPlugin {
        triggers: vec![trigger("emoji", "em")],
        items: vec![sample_item("emoji:a", 500), sample_item("emoji:b", 100)],
    }));
    let before = engine.search("em smile", 10).await;
    assert_eq!(before.items[0].id, "emoji:a");

    engine.record_activation("em smile", "emoji:b");

    let after = engine.search("em smile", 10).await;
    assert_eq!(after.items[0].id, "emoji:b");
}

#[tokio::test]
async fn partial_plugin_names_complete_into_the_trigger() {
    let engine = empty_engine(Arc::new(StaticPlugin {
        triggers: vec![PluginTriggerMeta {
            plugin_id: "color-converter".to_string(),
            name: "Color Converter".to_string(),
            trigger: "color".to_string(),
            icon_key: "palette".to_string(),
            accent_hex: "#EC4899".to_string(),
            placeholder: "Enter a color".to_string(),
            debounce_ms: 0,
        }],
        items: vec![SearchItem {
            id: "color-converter:hint:usage".to_string(),
            title: "Enter a color".to_string(),
            subtitle: "Use #hex".to_string(),
            kind: ItemKind::Plugin,
            icon_key: "palette".to_string(),
            path: None,
            preview_text: None,
            badge: None,
            autocomplete: None,
            score: 1,
            primary_action: ItemAction::CopyText {
                text: "Enter a color".to_string(),
            },
            secondary_actions: Vec::new(),

            control: None,
        }],
    }));

    let partial = engine.search("col", 30).await;
    assert!(partial.trigger_badge.is_none());
    let entry = partial
        .items
        .iter()
        .find(|item| item.id == "plugin-entry:color-converter")
        .expect("Color Converter discovery row");
    assert_eq!(entry.title, "Color Converter");
    assert_eq!(entry.badge.as_deref(), Some("color"));
    assert_eq!(entry.autocomplete.as_deref(), Some("color "));
    assert!(matches!(
        &entry.primary_action,
        ItemAction::CompleteQuery { query } if query == "color "
    ));
    let index = partial
        .items
        .iter()
        .position(|item| item.id == "plugin-entry:color-converter")
        .unwrap();
    assert!(
        index < 3,
        "Color Converter should sit near the top, at {index}"
    );

    let typed = engine.search("color", 20).await;
    assert_eq!(typed.trigger_badge.unwrap().kind, TriggerKind::Plugin);
    assert!(typed.items.iter().any(|item| matches!(
        &item.primary_action,
        ItemAction::CompleteQuery { query } if query == "color "
    )));

    let short = engine.search("c", 20).await;
    assert!(
        short
            .items
            .iter()
            .all(|item| !item.id.starts_with("plugin-entry:"))
    );
}

#[test]
fn global_tiers_enforce_exact_trigger_intent_apps_and_url_ordering() {
    use super::tiers::{apply_global_tiers, direct_url_item};
    use crate::context_rank::rank_items_smart;
    use std::collections::HashMap;

    // 1. Exact trigger (`wm`) beats loose fuzzy app (`WebStorm`) and prefix file.
    let mut wm_trigger = sample_item("plugin-entry:window-manager", 500);
    wm_trigger.title = "Window Manager".to_string();
    wm_trigger.badge = Some("wm".to_string());
    let mut fuzzy_app = sample_item("app:/Applications/WebStorm.app", 180);
    fuzzy_app.title = "WebStorm".to_string();
    fuzzy_app.kind = ItemKind::Application;
    let mut file = sample_item("file:/tmp/wm_notes.txt", 8_000);
    file.title = "wm_notes.txt".to_string();
    file.kind = ItemKind::File;
    let mut wm_items = vec![file, fuzzy_app, wm_trigger];
    apply_global_tiers(&mut wm_items, "wm", None);
    rank_items_smart(&mut wm_items, "wm", None, &HashMap::new());
    assert_eq!(wm_items[0].id, "plugin-entry:window-manager");
    assert_eq!(wm_items[1].kind, ItemKind::Application);
    assert_eq!(wm_items[2].kind, ItemKind::File);

    // 2. Prefix app (`Safari`) beats System Setting and prefix-matching file (`safari_notes.txt`).
    let mut app = sample_item("app:/Applications/Safari.app", 120);
    app.title = "Safari".to_string();
    app.kind = ItemKind::Application;
    let mut setting = sample_item("setting:network", 120);
    setting.title = "Safari Settings".to_string();
    setting.kind = ItemKind::SystemSetting;
    let mut saf_file = sample_item("file:/tmp/safari_notes.txt", 8_000);
    saf_file.title = "safari_notes.txt".to_string();
    saf_file.kind = ItemKind::File;
    let mut saf_items = vec![saf_file, setting, app];
    apply_global_tiers(&mut saf_items, "saf", None);
    rank_items_smart(&mut saf_items, "saf", None, &HashMap::new());
    assert_eq!(saf_items[0].kind, ItemKind::Application);
    assert_eq!(saf_items[1].kind, ItemKind::SystemSetting);
    assert_eq!(saf_items[2].kind, ItemKind::File);

    // 3. Pasted URL orders: Open URL > Clean URL > QR Code.
    let url = "https://github.com/draki-apps/spark?utm_source=x";
    let open = direct_url_item(url).expect("direct url item");
    let mut clean = sample_item("web-clipper:clean", 1_500);
    clean.title = "Clean URL".to_string();
    let mut qr = sample_item("qr-code:1", 1_250);
    qr.title = "QR Code · github.com".to_string();
    qr.kind = ItemKind::File;
    qr.icon_key = "qrcode".to_string();
    let mut url_items = vec![qr, clean, open];
    apply_global_tiers(&mut url_items, url, None);
    rank_items_smart(&mut url_items, url, None, &HashMap::new());
    assert!(url_items[0].id.starts_with("direct-url:"));
    assert_eq!(url_items[1].id, "web-clipper:clean");
    assert_eq!(url_items[2].id, "qr-code:1");

    // 4. Bare word `white` stays below prefix app `Whiteboard`, while `#fff` hits T1 above apps.
    let mut wb = sample_item("app:/Applications/Whiteboard.app", 100);
    wb.title = "Whiteboard".to_string();
    wb.kind = ItemKind::Application;
    let mut css = sample_item("color-picker:white", 1_400);
    css.title = "#FFFFFF".to_string();
    let mut word_items = vec![css.clone(), wb.clone()];
    apply_global_tiers(&mut word_items, "white", None);
    rank_items_smart(&mut word_items, "white", None, &HashMap::new());
    assert_eq!(word_items[0].kind, ItemKind::Application);

    let mut hex_items = vec![wb, css];
    apply_global_tiers(&mut hex_items, "#fff", None);
    rank_items_smart(&mut hex_items, "#fff", None, &HashMap::new());
    assert_eq!(hex_items[0].id, "color-picker:white");
}

#[tokio::test]
async fn browse_route_runs_off_blocking_pool_and_preserves_pin() {
    use crate::context_rank::SummonContext;

    let root = tempfile::tempdir().unwrap();
    let hidden = root.path().join(".pinned_env");
    std::fs::write(&hidden, b"KEY=1").unwrap();
    std::fs::write(root.path().join("visible.txt"), b"ok").unwrap();

    let engine = empty_engine(Arc::new(DummyPluginProvider));
    let query = format!("{}/", root.path().display());
    let ctx = SummonContext {
        pin_path: Some(hidden.to_string_lossy().into_owned()),
        ..SummonContext::default()
    };
    let response = engine.search_with_context(&query, 10, &ctx).await;
    assert_eq!(response.trigger_badge.unwrap().kind, TriggerKind::Files);
    assert!(
        response
            .items
            .iter()
            .any(|item| item.title == "visible.txt")
    );
    assert!(
        response
            .items
            .iter()
            .any(|item| item.title == ".pinned_env")
    );
}
