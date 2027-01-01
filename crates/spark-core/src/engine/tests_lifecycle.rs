use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use super::SparkEngine;
use super::route::is_web_kind;
use super::test_support::{SlowPlugin, StaticPlugin, empty_engine};
use crate::apps::{AppEntry, AppIndex};
use crate::context_rank::SummonContext;
use crate::model::{AsyncClose, DummyPluginProvider, ItemKind, TriggerKind};

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn superseded_search_cancels_the_previous_generation() {
    let started = Arc::new(AtomicUsize::new(0));
    let engine = Arc::new(empty_engine(Arc::new(SlowPlugin {
        started: Arc::clone(&started),
        delay: Duration::from_secs(30),
    })));
    let first_engine = Arc::clone(&engine);
    let first = tokio::spawn(async move { first_engine.search("slow z", 5).await });
    let deadline = tokio::time::Instant::now() + Duration::from_secs(2);
    while started.load(Ordering::SeqCst) == 0 {
        if tokio::time::Instant::now() > deadline {
            panic!("slow plugin did not start");
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let began = tokio::time::Instant::now();
    let second = engine.search("cb", 5).await;
    assert!(began.elapsed() < Duration::from_secs(2));
    assert_eq!(second.generation, 2);
    assert_eq!(second.trigger_badge.unwrap().kind, TriggerKind::Clipboard);
    let first = tokio::time::timeout(Duration::from_secs(2), first)
        .await
        .expect("cancelled search hung")
        .expect("search task");
    assert_eq!(first.generation, 1);
    assert_eq!(first.status_hint, "Cancelled");
    assert!(first.items.iter().all(|item| !item.id.starts_with("slow:")));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn cancel_active_search_aborts_without_starting_another_generation() {
    let started = Arc::new(AtomicUsize::new(0));
    let engine = Arc::new(empty_engine(Arc::new(SlowPlugin {
        started: Arc::clone(&started),
        delay: Duration::from_secs(30),
    })));
    let first_engine = Arc::clone(&engine);
    let first = tokio::spawn(async move { first_engine.search("slow z", 5).await });
    let deadline = tokio::time::Instant::now() + Duration::from_secs(2);
    while started.load(Ordering::SeqCst) == 0 {
        if tokio::time::Instant::now() > deadline {
            panic!("slow plugin did not start");
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let began = tokio::time::Instant::now();
    engine.cancel_active_search();
    let first = tokio::time::timeout(Duration::from_secs(2), first)
        .await
        .expect("cancelled search hung")
        .expect("search task");
    assert!(began.elapsed() < Duration::from_secs(2));
    assert_eq!(first.generation, 1);
    assert_eq!(first.status_hint, "Cancelled");
    assert!(first.items.iter().all(|item| !item.id.starts_with("slow:")));
}

#[tokio::test]
async fn execute_close_and_activation_are_safe() -> anyhow::Result<()> {
    let engine = empty_engine(Arc::new(StaticPlugin {
        triggers: Vec::new(),
        items: Vec::new(),
    }));
    engine.record_activation("notes", "app:notes");
    engine.reload_apps();
    let outcome = engine
        .execute_plugin_action("plug", "copy", "hello")
        .await?;
    assert_eq!(outcome.toast.as_deref(), Some("hello"));
    let missing = SparkEngine::with_apps(
        AppIndex::from_entries(Vec::<AppEntry>::new()),
        Arc::clone(engine.clipboard()),
        Arc::new(DummyPluginProvider),
    );
    assert!(
        missing
            .execute_plugin_action("missing", "run", "")
            .await
            .is_err()
    );
    missing.close().await;
    assert!(missing.scope.is_cancelled());
    Ok(())
}

#[tokio::test]
async fn browse_with_pin_keeps_a_hidden_file_past_the_limit() {
    let root = tempfile::tempdir().expect("tempdir");
    std::fs::create_dir(root.path().join("zeta")).unwrap();
    let env = root.path().join(".env");
    std::fs::write(&env, b"secret").unwrap();
    std::fs::write(root.path().join(".other"), b"no").unwrap();
    for index in 0..8 {
        std::fs::write(root.path().join(format!("file-{index:02}.txt")), b"x").unwrap();
    }
    let engine = empty_engine(Arc::new(DummyPluginProvider));
    let ctx = SummonContext {
        pin_path: Some(env.to_string_lossy().into_owned()),
        ..SummonContext::default()
    };
    let query = format!("{}/", root.path().display());
    let response = engine.search_with_context(&query, 1, &ctx).await;
    assert_eq!(response.trigger_badge.unwrap().kind, TriggerKind::Files);
    assert!(response.items.iter().any(|item| item.title == ".env"));
    assert!(response.items.iter().all(|item| item.title != ".other"));
    assert!(response.items.len() > 1);
}

#[tokio::test]
async fn browse_root_uses_the_files_trigger() {
    let engine = empty_engine(Arc::new(DummyPluginProvider));
    let response = engine.search("/", 5).await;
    assert_eq!(response.trigger_badge.unwrap().kind, TriggerKind::Files);
    assert_eq!(response.generation, 1);
    let again = engine.search("ddg rust", 5).await;
    assert_eq!(again.generation, 2);
    assert!(
        again
            .trigger_badge
            .as_ref()
            .is_some_and(|badge| is_web_kind(badge.kind))
    );
}

#[tokio::test]
async fn empty_query_is_lazy_and_promotes_clipboard_in_text_input() {
    let started = Arc::new(AtomicUsize::new(0));
    let engine = empty_engine(Arc::new(SlowPlugin {
        started: Arc::clone(&started),
        delay: Duration::from_secs(30),
    }));
    let focused = SummonContext {
        focused_in_text_input: true,
        frontmost_app: Some("Notes".to_string()),
        ..SummonContext::default()
    };
    let response = engine.search_with_context("", 10, &focused).await;
    assert_eq!(
        started.load(Ordering::SeqCst),
        0,
        "empty query must never wake slow plugins"
    );
    assert!(!response.items.is_empty());
    assert_eq!(response.items[0].title, "Clipboard History");
    assert_eq!(response.items[0].badge.as_deref(), Some("→ Paste"));
}

#[tokio::test]
async fn disabling_core_plugins_suppresses_their_triggers_and_results() {
    let engine = empty_engine(Arc::new(DummyPluginProvider));
    assert!(engine.set_core_plugin_enabled("web-search", false));
    assert!(engine.set_core_plugin_enabled("calculator", false));
    assert!(engine.set_core_plugin_enabled("clipboard", false));

    let web = engine.search("gg rust", 5).await;
    assert!(web.trigger_badge.is_none());

    let calc = engine.search("2 + 2", 5).await;
    assert!(
        calc.items
            .iter()
            .all(|item| item.kind != ItemKind::Calculator)
    );

    let clip = engine.search("cb hello", 5).await;
    assert!(clip.trigger_badge.is_none());
}

#[tokio::test]
async fn disabling_files_skips_search_browse_and_empty_state() {
    let engine = empty_engine(Arc::new(DummyPluginProvider));
    assert!(engine.is_core_plugin_enabled("files"));
    assert!(!engine.set_core_plugin_enabled("not-a-core-plugin", false));

    let empty = engine.search("", 20).await;
    assert!(empty.items.iter().any(|item| item.id == "empty:files"));

    let rooted = engine.search("/", 5).await;
    assert_eq!(rooted.trigger_badge.unwrap().kind, TriggerKind::Files);
    let home = engine.search("~", 5).await;
    assert_eq!(home.trigger_badge.unwrap().keyword, "~");
    engine.file_search_fanouts.store(0, Ordering::Relaxed);
    let named = engine.search("f notes", 5).await;
    assert_eq!(named.trigger_badge.unwrap().kind, TriggerKind::Files);
    assert!(named.status_hint.ends_with("files"));
    assert_eq!(engine.file_search_fanouts.load(Ordering::Relaxed), 1);

    assert!(engine.set_core_plugin_enabled("files", false));
    assert!(!engine.is_core_plugin_enabled("files"));
    engine.file_search_fanouts.store(0, Ordering::Relaxed);

    let empty = engine.search("", 20).await;
    assert!(empty.items.iter().all(|item| item.id != "empty:files"));
    assert!(empty.items.iter().all(|item| item.title != "Browse Files"));

    for query in ["/", "~", "f notes", "~/Desktop", "/tmp"] {
        let response = engine.search(query, 8).await;
        let routed_to_files = response
            .trigger_badge
            .as_ref()
            .is_some_and(|badge| badge.kind == TriggerKind::Files);
        assert!(!routed_to_files, "{query} still routed to files");
        assert!(
            response
                .items
                .iter()
                .all(|item| { !matches!(item.kind, ItemKind::File | ItemKind::Directory) }),
            "{query} returned filesystem rows while files were disabled"
        );
    }
    let global = engine.search("notes", 8).await;
    assert!(global.trigger_badge.is_none());
    assert!(
        global
            .items
            .iter()
            .all(|item| !matches!(item.kind, ItemKind::File | ItemKind::Directory))
    );
    assert_eq!(engine.file_search_fanouts.load(Ordering::Relaxed), 0);

    assert!(engine.set_core_plugin_enabled("files", true));
    let empty = engine.search("", 20).await;
    assert!(empty.items.iter().any(|item| item.id == "empty:files"));
    let rooted = engine.search("/", 4).await;
    assert_eq!(rooted.trigger_badge.unwrap().kind, TriggerKind::Files);
    let home = engine.search("~", 4).await;
    assert_eq!(home.trigger_badge.unwrap().kind, TriggerKind::Files);
    engine.file_search_fanouts.store(0, Ordering::Relaxed);
    let named = engine.search("f notes", 5).await;
    assert_eq!(named.trigger_badge.unwrap().kind, TriggerKind::Files);
    let _global = engine.search("notes", 8).await;
    assert_eq!(engine.file_search_fanouts.load(Ordering::Relaxed), 2);
}
