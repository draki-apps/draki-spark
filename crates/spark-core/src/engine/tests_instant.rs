use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use super::SparkEngine;
use super::frecency::FrecencyStore;
use super::test_support::SlowPlugin;
use crate::apps::{AppEntry, AppIndex};
use crate::bdd_fixture::{BddFixture, BddFixtureRuntime, TestFixtureGuard};
use crate::clipboard::ClipboardStore;
use crate::context_rank::SummonContext;
use crate::model::{DummyPluginProvider, ItemKind, TriggerKind};

fn app(name: &str, path: &str, keywords: &[&str]) -> AppEntry {
    AppEntry {
        name: name.to_string(),
        path: path.to_string(),
        bundle_id: None,
        is_setting: false,
        keywords: keywords.iter().map(|k| (*k).to_string()).collect(),
    }
}

#[test]
fn search_instant_local_resolves_pure_in_memory_routes_without_tokio_or_plugins() {
    let started = Arc::new(AtomicUsize::new(0));
    let apps = AppIndex::from_entries(vec![
        app("Safari", "/Applications/Safari.app", &["browser"]),
        app("WeChat", "/Applications/WeChat.app", &["微信"]),
    ]);
    let clipboard = Arc::new(ClipboardStore::open_in_memory().expect("clipboard"));
    let dir = tempfile::tempdir().expect("tempdir");
    let engine = SparkEngine::with_storage(
        apps,
        clipboard,
        Arc::new(SlowPlugin {
            started: Arc::clone(&started),
            delay: Duration::from_secs(30),
        }),
        dir.path(),
        FrecencyStore::in_memory(),
    );
    let ctx = SummonContext {
        focused_in_text_input: true,
        frontmost_app: Some("Notes".to_string()),
        pin_path: None,
    };

    // 1. Empty state resolves synchronously with zero plugin wakeups and needs no Tier-2.
    let empty = engine
        .search_instant_local("", 10, &ctx)
        .expect("empty instant response");
    assert_eq!(empty.items.first().map(|i| i.id.as_str()), Some("empty:cb"));
    assert!(!engine.needs_async_tier2("", 10));

    // 2. Explicit calculator resolves synchronously with zero Tier-2 needed.
    let calc = engine
        .search_instant_local("=2 + 2 * 5", 10, &SummonContext::default())
        .expect("calc instant response");
    assert_eq!(calc.items[0].kind, ItemKind::Calculator);
    assert!(calc.items[0].title.contains("12"));
    assert!(!engine.needs_async_tier2("=2 + 2 * 5", 10));

    // 3. AppIndex (fuzzy + Pinyin), system_query, plugin_discovery_items, and web_search resolve instantly.
    let app_hit = engine
        .search_instant_local("wx", 10, &SummonContext::default())
        .expect("pinyin app instant response");
    assert_eq!(app_hit.items[0].title, "WeChat");

    let sys_hit = engine
        .search_instant_local("sleep", 10, &SummonContext::default())
        .expect("system command instant response");
    assert!(
        sys_hit
            .items
            .iter()
            .any(|item| item.kind == ItemKind::SystemCommand)
    );

    let discovery = engine
        .search_instant_local("slo", 10, &SummonContext::default())
        .expect("plugin discovery instant response");
    assert!(
        discovery
            .items
            .iter()
            .any(|item| item.id == "plugin-entry:slow")
    );

    let web = engine
        .search_instant_local("gg rust async", 10, &SummonContext::default())
        .expect("web instant response");
    assert_eq!(
        web.trigger_badge.as_ref().map(|b| b.kind),
        Some(TriggerKind::WebGoogle)
    );
    assert!(!engine.needs_async_tier2("gg rust async", 10));

    // 4. Cold file search, directory browse, clipboard, and non-web plugin routes defer to Tier-2.
    assert!(
        engine
            .search_instant_local("f report", 10, &SummonContext::default())
            .is_none()
    );
    assert!(engine.needs_async_tier2("f report", 10));
    assert!(
        engine
            .search_instant_local("/tmp/", 10, &SummonContext::default())
            .is_none()
    );
    assert!(
        engine
            .search_instant_local("cb secret", 10, &SummonContext::default())
            .is_none()
    );
    assert!(
        engine
            .search_instant_local("slow query", 10, &SummonContext::default())
            .is_none()
    );
    assert_eq!(
        started.load(Ordering::SeqCst),
        0,
        "Tier-1 instant search must never wake async plugins"
    );
    assert_eq!(engine.file_search_fanouts.load(Ordering::Relaxed), 0);
}

#[tokio::test]
async fn warm_file_search_cache_promotes_file_and_global_routes_to_tier1() {
    let temp = tempfile::tempdir().expect("tempdir");
    let home = temp.path().join("home");
    let docs = home.join("Docs");
    std::fs::create_dir_all(&docs).expect("create docs");
    let report = docs.join("quarterly_report_2027.md");
    std::fs::write(&report, b"# Report").expect("write report");

    let fixture = Arc::new(BddFixtureRuntime::new(BddFixture {
        home_dir: Some(home.to_string_lossy().into_owned()),
        ..BddFixture::default()
    }));
    let _guard = TestFixtureGuard::enter(fixture);

    let clipboard = Arc::new(ClipboardStore::open_in_memory().expect("clipboard"));
    let engine = SparkEngine::with_storage(
        AppIndex::from_entries(Vec::new()),
        clipboard,
        Arc::new(DummyPluginProvider),
        temp.path(),
        FrecencyStore::in_memory(),
    );
    let ctx = SummonContext::default();

    // Cold `f quarterly_report`: Tier-1 returns None and needs Tier-2.
    assert!(
        engine
            .search_instant_local("f quarterly_report", 10, &ctx)
            .is_none()
    );
    assert!(engine.needs_async_tier2("f quarterly_report", 10));

    // Tier-2 populates the warm file search cache.
    let cold = engine.search("f quarterly_report", 10).await;
    assert_eq!(cold.items.len(), 1);
    assert_eq!(cold.items[0].title, "quarterly_report_2027.md");
    assert_eq!(engine.file_search_fanouts.load(Ordering::Relaxed), 1);

    // Warm `f quarterly_report` and global `quarterly_report` resolve in Tier-1 with zero fanouts!
    assert!(!engine.needs_async_tier2("f quarterly_report", 10));
    assert!(!engine.needs_async_tier2("quarterly_report", 10));

    let warm_f = engine
        .search_instant_local("f quarterly_report", 10, &ctx)
        .expect("warm FileSearch Tier-1 hit");
    assert_eq!(warm_f.items.len(), 1);
    assert_eq!(warm_f.items[0].title, "quarterly_report_2027.md");

    let warm_global = engine
        .search_instant_local("quarterly_report", 10, &ctx)
        .expect("warm Global file Tier-1 hit");
    assert!(
        warm_global
            .items
            .iter()
            .any(|item| item.title == "quarterly_report_2027.md")
    );
    assert_eq!(
        engine.file_search_fanouts.load(Ordering::Relaxed),
        1,
        "warm Tier-1 hits must not spawn additional file search fanouts"
    );
}
