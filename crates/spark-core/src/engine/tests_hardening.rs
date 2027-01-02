use std::borrow::Cow;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use super::frecency::FrecencyStore;
use super::providers::rank_and_dedupe;
use super::test_support::{StaticPlugin, empty_engine, sample_item, trigger};
use super::warm_cache::{
    MAX_WARM_QUERY_BYTES, WARM_FILE_CACHE_CAPACITY, WARM_FILE_CACHE_MAX_BYTES, WARM_FILE_CACHE_TTL,
    WarmFileCache, normalize_warm_query,
};
use super::{MAX_LOCAL_QUERY_BYTES, SparkEngine, clamp_query_utf8};
use crate::apps::{AppEntry, AppIndex};
use crate::clipboard::ClipboardStore;
use crate::context_rank::SummonContext;
use crate::model::{ItemKind, TriggerKind};

fn test_app(name: &str, path: &str, keywords: &[&str]) -> AppEntry {
    AppEntry {
        name: name.to_string(),
        path: path.to_string(),
        bundle_id: None,
        is_setting: false,
        keywords: keywords.iter().map(|k| (*k).to_string()).collect(),
    }
}

#[test]
fn tier1_dedup_empty_cjk_fullwidth_and_long_queries_are_deterministic() {
    // 1. Deduplication across both small (<= 32 inline) and large (> 32 map) batches:
    //    strictly higher score wins; equal-score ties keep the first-emitted item stably.
    let mut first_tie = sample_item("dup-tie", 500);
    first_tie.subtitle = "first".to_string();
    let mut second_tie = sample_item("dup-tie", 500);
    second_tie.subtitle = "second".to_string();
    let low = sample_item("dup-win", 100);
    let mut high = sample_item("dup-win", 900);
    high.subtitle = "winner".to_string();

    let small_out = rank_and_dedupe(
        vec![
            first_tie.clone(),
            second_tie.clone(),
            low.clone(),
            high.clone(),
        ],
        10,
        "",
        None,
        &HashMap::new(),
    );
    assert_eq!(small_out.len(), 2);
    assert_eq!(small_out[0].id, "dup-win");
    assert_eq!(small_out[0].subtitle, "winner");
    assert_eq!(small_out[1].id, "dup-tie");
    assert_eq!(small_out[1].subtitle, "first");

    let mut large_batch = vec![first_tie, second_tie, low, high];
    for idx in 0..40 {
        large_batch.push(sample_item(&format!("filler-{idx:02}"), 10));
    }
    let large_out = rank_and_dedupe(large_batch, 10, "", None, &HashMap::new());
    assert_eq!(large_out[0].id, "dup-win");
    assert_eq!(large_out[0].subtitle, "winner");
    assert_eq!(large_out[1].id, "dup-tie");
    assert_eq!(large_out[1].subtitle, "first");

    // 2. Empty, ASCII whitespace, and CJK ideographic space (`\u{3000}`) resolve identically.
    let dir = tempfile::tempdir().expect("tempdir");
    let clipboard = Arc::new(ClipboardStore::open_in_memory().expect("clipboard"));
    let engine = SparkEngine::with_storage(
        AppIndex::from_entries(vec![
            test_app("Safari", "/opt/apps/Safari.app", &["browser"]),
            test_app("微信", "/opt/apps/WeChat.app", &["wechat"]),
            test_app("重庆银行工作台", "/opt/apps/CQBank.app", &["bank"]),
        ]),
        clipboard,
        Arc::new(StaticPlugin {
            triggers: vec![trigger("quicklinks", "ql")],
            items: Vec::new(),
        }),
        dir.path(),
        FrecencyStore::in_memory(),
    );
    let ctx = SummonContext::default();
    for blank in ["", "   ", "\t\n", "\u{3000}\u{3000}"] {
        let resp = engine.search_instant_local(blank, 10, &ctx).expect("blank");
        assert!(!engine.needs_async_tier2(blank, 10));
        assert!(resp.trigger_badge.is_none());
        assert!(!resp.items.is_empty());
    }

    // 3. CJK literal, polyphonic Pinyin initials, and fullwidth `＝` calculator prefix.
    let cjk = engine.search_instant_local("微信", 10, &ctx).expect("cjk");
    assert_eq!(cjk.items[0].title, "微信");
    let poly = engine.search_instant_local("cqyh", 10, &ctx).expect("poly");
    assert_eq!(poly.items[0].title, "重庆银行工作台");
    let fw_calc = engine
        .search_instant_local("＝（１０ ＋ ２０）× ３", 10, &ctx)
        .expect("fullwidth calc");
    assert_eq!(fw_calc.items[0].kind, ItemKind::Calculator);
    assert_eq!(fw_calc.items[0].title, "90");
    assert!(!engine.needs_async_tier2("＝（１０ ＋ ２０）× ３", 10));

    // 4. Long queries (> 1 KiB, ASCII and multi-byte 3-byte CJK / 4-byte emoji boundaries)
    //    never panic on UTF-8 char slicing and finish deterministically.
    let cjk_long = format!("微信{}", "端到端延迟测试".repeat(300)); // > 6 KiB (3B/char)
    let emoji_long = format!("🚀{}", "👨‍👩‍👧‍👦".repeat(200)); // > 5 KiB (4B scalars)
    let ascii_long = format!("safari {}", "x".repeat(4_096));
    for long_q in [&cjk_long, &emoji_long, &ascii_long] {
        assert!(long_q.len() > MAX_LOCAL_QUERY_BYTES * 3);
        let clamped = clamp_query_utf8(long_q, MAX_LOCAL_QUERY_BYTES);
        assert!(clamped.len() <= MAX_LOCAL_QUERY_BYTES);
        let r1 = engine
            .search_instant_local(long_q, 10, &ctx)
            .expect("tier1");
        let r2 = engine
            .search_instant_local(long_q, 10, &ctx)
            .expect("tier1");
        let ids1: Vec<&str> = r1.items.iter().map(|i| i.id.as_str()).collect();
        let ids2: Vec<&str> = r2.items.iter().map(|i| i.id.as_str()).collect();
        assert_eq!(ids1, ids2);
        let _ = engine.needs_async_tier2(long_q, 10);
        engine.record_activation(long_q, "app:/opt/apps/Safari.app");
    }
    let norm = FrecencyStore::normalize_query(&cjk_long);
    assert!(norm.len() <= MAX_LOCAL_QUERY_BYTES);
}

#[test]
fn warm_file_cache_enforces_lru_promotion_ttl_expiry_and_byte_budget() {
    assert!(matches!(
        normalize_warm_query("safari_report"),
        Some(Cow::Borrowed("safari_report"))
    ));
    assert!(matches!(
        normalize_warm_query("微信报告"),
        Some(Cow::Borrowed("微信报告"))
    ));
    assert!(matches!(
        normalize_warm_query("Safari_Report"),
        Some(Cow::Owned(ref s)) if s == "safari_report"
    ));
    assert!(normalize_warm_query(&"a".repeat(MAX_WARM_QUERY_BYTES + 1)).is_none());

    let mut cache = WarmFileCache::default();
    let root = PathBuf::from("/opt/virtual-root");
    let t0 = Instant::now();
    let item: Arc<[crate::model::SearchItem]> = Arc::from(vec![sample_item("file:a", 50)]);

    // Fill capacity and promote `q0` via `get` so `q1` becomes LRU victim.
    for idx in 0..WARM_FILE_CACHE_CAPACITY {
        cache.insert(root.clone(), format!("q{idx}"), 10, Arc::clone(&item), t0);
    }
    assert!(cache.get(&root, "q0", 5, t0).is_some());
    cache.insert(root.clone(), "q_new".to_string(), 10, Arc::clone(&item), t0);
    assert!(
        cache.contains_fresh(&root, "q0", 10, t0),
        "recently accessed entry must be promoted by LRU"
    );
    assert!(
        !cache.contains_fresh(&root, "q1", 10, t0),
        "oldest unaccessed entry must be evicted at capacity"
    );

    // TTL expiry evicts stale entries cleanly and resets byte accounting.
    let expired = t0 + WARM_FILE_CACHE_TTL + Duration::from_millis(1);
    assert!(cache.get(&root, "q0", 5, expired).is_none());
    assert!(cache.entries.is_empty());
    assert_eq!(cache.total_bytes, 0);

    // Byte budget cap evicts older heavy entries and rejects single oversized blobs.
    let big_str = "b".repeat(128 * 1024);
    let mut heavy_item = sample_item(&big_str, 10);
    heavy_item.preview_text = Some(big_str.clone());
    let heavy_arc: Arc<[crate::model::SearchItem]> = Arc::from(vec![heavy_item]);
    for idx in 0..16 {
        cache.insert(
            root.clone(),
            format!("heavy-{idx}"),
            10,
            Arc::clone(&heavy_arc),
            t0,
        );
        assert!(cache.total_bytes <= WARM_FILE_CACHE_MAX_BYTES);
    }
    assert!(!cache.contains_fresh(&root, "heavy-0", 10, t0));
    assert!(cache.contains_fresh(&root, "heavy-15", 10, t0));
}

#[test]
fn trigger_routing_and_poisoned_locks_recover_without_panicking() {
    let engine = empty_engine(Arc::new(StaticPlugin {
        triggers: vec![trigger("notes-plugin", "nt")],
        items: Vec::new(),
    }));

    // Bare `f` stays global while `f doc` routes to FileSearch; web and plugin triggers classify cleanly.
    let (ctx_bare_f, badge_bare_f) = engine.parse_query("f", 1, 10);
    assert!(ctx_bare_f.trigger.is_none() && badge_bare_f.is_none());
    let (_, badge_f) = engine.parse_query("f budget", 1, 10);
    assert_eq!(badge_f.map(|b| b.kind), Some(TriggerKind::Files));
    let (_, badge_nt) = engine.parse_query("NTroadmap", 1, 10);
    assert!(badge_nt.is_none());
    let (ctx_nt, badge_nt_ok) = engine.parse_query("NT   roadmap  ", 1, 10);
    assert_eq!(ctx_nt.trigger.as_deref(), Some("nt"));
    assert_eq!(ctx_nt.terms, "roadmap");
    assert_eq!(badge_nt_ok.map(|b| b.kind), Some(TriggerKind::Plugin));

    // Poisoning `apps` RwLock and `active_cancel` Mutex must never panic Tier-1 search.
    let apps_ref = Arc::clone(&engine.apps);
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _guard = apps_ref.write().unwrap();
        panic!("simulate poisoned apps rwlock");
    }));
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _guard = engine.active_cancel.lock().unwrap();
        panic!("simulate poisoned active_cancel mutex");
    }));

    let recovered = engine
        .search_instant_local("sleep", 5, &SummonContext::default())
        .expect("recovered Tier-1 search");
    assert!(!recovered.items.is_empty());
    engine.cancel_active_search();
}
