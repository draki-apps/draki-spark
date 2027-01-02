use std::sync::Arc;

use super::SparkEngine;
use super::frecency::{FrecencyStore, HALF_LIFE_DAYS, LATCH_MIN_CONSECUTIVE, decayed_weight};
use super::test_support::{StaticPlugin, empty_engine, sample_item, trigger};
use crate::apps::{AppEntry, AppIndex};
use crate::clipboard::ClipboardStore;
use crate::model::DummyPluginProvider;

const DAY_MS: i64 = 86_400_000;

fn app_entry(name: &str, path: &str) -> AppEntry {
    AppEntry {
        name: name.to_string(),
        path: path.to_string(),
        bundle_id: None,
        is_setting: false,
        keywords: Vec::new(),
    }
}

#[test]
fn frecency_enforces_two_consecutive_launches_and_fourteen_day_half_life() {
    assert_eq!(LATCH_MIN_CONSECUTIVE, 2);
    assert!((HALF_LIFE_DAYS - 14.0).abs() < f64::EPSILON);

    let store = FrecencyStore::in_memory();
    let t0 = 1_700_000_000_000_i64;

    // One accidental click must NOT latch a prefix.
    store.record_at("no", "app:/Apps/Notion.app", t0);
    assert_eq!(store.latched_item_at("no", t0), None);
    let first = store.entry("no", "app:/Apps/Notion.app").expect("entry");
    assert_eq!(first.launch_count, 1);
    assert_eq!(first.consecutive_count, 1);

    // Interleaved launch of another item resets Notion's consecutive streak.
    store.record_at("no", "app:/Apps/Notes.app", t0 + 1_000);
    assert_eq!(store.latched_item_at("no", t0 + 1_000), None);
    assert_eq!(
        store
            .entry("no", "app:/Apps/Notion.app")
            .unwrap()
            .consecutive_count,
        0
    );

    // Even a second non-consecutive click on Notion keeps consecutive_count == 1 (no latch).
    store.record_at("no", "app:/Apps/Notion.app", t0 + 2_000);
    assert_eq!(store.latched_item_at("no", t0 + 2_000), None);
    assert_eq!(
        store
            .entry("no", "app:/Apps/Notion.app")
            .unwrap()
            .launch_count,
        2
    );
    assert_eq!(
        store
            .entry("no", "app:/Apps/Notion.app")
            .unwrap()
            .consecutive_count,
        1
    );

    // Two consecutive launches on Notion engage the latch.
    store.record_at("no", "app:/Apps/Notion.app", t0 + 3_000);
    assert_eq!(
        store.latched_item_at("no", t0 + 3_000).as_deref(),
        Some("app:/Apps/Notion.app")
    );

    // Verify 14-day exponential half-life decay: weight halves at 14d and quarters at 28d.
    let fresh = decayed_weight(8, t0, t0);
    let after_14d = decayed_weight(8, t0, t0 + 14 * DAY_MS);
    let after_28d = decayed_weight(8, t0, t0 + 28 * DAY_MS);
    assert!((fresh - 8.0).abs() < 1e-9);
    assert!((after_14d - 4.0).abs() < 1e-9);
    assert!((after_28d - 2.0).abs() < 1e-9);

    // Recent item outranks stale item with higher raw count after decay.
    let decay_store = FrecencyStore::in_memory();
    for step in 0..4 {
        decay_store.record_at("stale", "app:/Apps/Stale.app", t0 + step);
    }
    let later = t0 + 42 * DAY_MS; // 3 half-lives -> 4 * 0.125 = 0.5
    decay_store.record_at("fresh", "app:/Apps/Fresh.app", later);
    decay_store.record_at("fresh", "app:/Apps/Fresh.app", later + 10);
    let top = decay_store.top_item_ids_at(4, later + 10);
    assert_eq!(
        top,
        vec![
            "app:/Apps/Fresh.app".to_string(),
            "app:/Apps/Stale.app".to_string()
        ]
    );
}

#[tokio::test]
async fn sqlite_frecency_persists_across_restarts_reload_apps_and_empty_state() -> anyhow::Result<()>
{
    let temp = tempfile::tempdir()?;
    let db_path = temp.path().join("frecency.sqlite");
    let config_dir = temp.path().join("config");

    let catalog = || {
        AppIndex::from_entries(vec![
            app_entry("Notes", "/Apps/Notes.app"),
            app_entry("Notion", "/Apps/Notion.app"),
            app_entry("Safari", "/Apps/Safari.app"),
        ])
    };
    let clipboard = Arc::new(ClipboardStore::open_in_memory()?);

    {
        let store = FrecencyStore::open(&db_path)?;
        let engine = SparkEngine::with_storage(
            catalog(),
            Arc::clone(&clipboard),
            Arc::new(DummyPluginProvider),
            &config_dir,
            store,
        );

        // One accidental launch of Notion for "notes" does NOT hijack exact "Notes".
        engine.record_activation("notes", "app:/Apps/Notion.app");
        let after_one = engine.search("notes", 5).await;
        assert_eq!(after_one.items[0].title, "Notes");

        // Second consecutive launch latches "notes" -> Notion.
        engine.record_activation("notes", "app:/Apps/Notion.app");
        let after_two = engine.search("notes", 5).await;
        assert_eq!(after_two.items[0].title, "Notion");

        // Survives reload_apps()!
        engine.reload_apps();
        assert_eq!(
            engine.frecency().latched_item("notes").as_deref(),
            Some("app:/Apps/Notion.app")
        );
    }

    // Reopen a brand-new SparkEngine from the same SQLite file (simulating restart).
    let reopened_store = FrecencyStore::open(&db_path)?;
    let reopened_engine = SparkEngine::with_storage(
        catalog(),
        clipboard,
        Arc::new(DummyPluginProvider),
        &config_dir,
        reopened_store,
    );
    let post_restart = reopened_engine.search("notes", 5).await;
    assert_eq!(post_restart.items[0].title, "Notion");

    // Empty query surfaces learned frecency item at the top without waking slow providers.
    let empty = reopened_engine.search("", 10).await;
    assert_eq!(empty.items[0].title, "Notion");
    Ok(())
}

#[tokio::test]
async fn single_click_on_plugin_item_does_not_hijack_until_second_consecutive_launch() {
    let engine = empty_engine(Arc::new(StaticPlugin {
        triggers: vec![trigger("emoji", "em")],
        items: vec![sample_item("emoji:a", 500), sample_item("emoji:b", 100)],
    }));

    engine.record_activation("em smile", "emoji:b");
    let after_one = engine.search("em smile", 10).await;
    assert_eq!(after_one.items[0].id, "emoji:a");

    engine.record_activation("em smile", "emoji:b");
    let after_two = engine.search("em smile", 10).await;
    assert_eq!(after_two.items[0].id, "emoji:b");
}
