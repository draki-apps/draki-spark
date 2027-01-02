//! Deterministic Keystroke-Latency & Allocation-Budget Performance Regression Gate Suite.
//!
//! Covers:
//! - Gate 1: 0ms Tier-1 Keystroke-to-Result Latency & Allocation Budget (100 sequential keystrokes
//!   plus 50 calculator expressions over 200 apps, 200 frecency entries, 200 history entries,
//!   50 Markdown notes, and a warm file search cache).
//! - Gate 2: Inline Ghost Autosuggestion & Reverse History (`Ctrl+R`) `< 500 µs` (`p99`) gate
//!   across 1,000 history entries with zero panics on CJK/emoji/mixed-case/empty inputs.
//! - Gate 3: Warm Pinyin lookup, `NotesStore` search across 100 Markdown notes, and
//!   `AppIndex::search` 1,000-keystroke + multi-thread burst stability with zero heap leaks.

mod fixtures;
mod gate_autosuggest_history;
mod gate_pinyin_notes_apps;
mod metrics;

use std::path::Path;
use std::sync::Arc;

use spark_core::apps::AppIndex;
use spark_core::bdd_fixture::{BddFixture, BddFixtureRuntime, TestFixtureGuard};
use spark_core::{
    AsyncClose, AutosuggestEngine, ClipboardStore, ItemKind, SparkEngine, SummonContext,
    clear_search_cache,
};

use fixtures::{
    FIXED_NOW_MS, StaticTriggerCatalog, build_100_sequential_keystrokes,
    build_calculator_expressions_50, build_synthetic_apps_200, seed_and_warm_files,
    seed_frecency_200, seed_markdown_notes, seed_query_history,
};
use metrics::{
    BenchClock, CountingAllocator, LatencyStats, acquire_bench_lock, measure_allocs,
    measure_ci_resilient, profile_label, rss_mib,
};

#[global_allocator]
static GLOBAL_COUNTING_ALLOC: CountingAllocator = CountingAllocator;

struct SearchCacheCleanup;

impl Drop for SearchCacheCleanup {
    fn drop(&mut self) {
        clear_search_cache();
    }
}

fn assert_isolated_item_paths(items: &[spark_core::SearchItem], temp_root: &Path) {
    for item in items {
        if let Some(p) = item.path.as_deref() {
            assert!(
                Path::new(p).starts_with(temp_root) || p.starts_with("/opt/spark-perf/"),
                "host path leaked into Tier-1 response: {p}"
            );
        }
    }
}

fn is_plain_word_or_trigger_fast_path(ks: &str) -> bool {
    let trimmed = ks.trim();
    trimmed.is_empty()
        || trimmed.starts_with("f ")
        || trimmed.starts_with("gg ")
        || trimmed.chars().all(|ch| ch.is_alphabetic() || ch == '_')
}

#[test]
fn gate1_tier1_keystroke_to_result_latency_and_allocation_budget() {
    let _serial = acquire_bench_lock();
    clear_search_cache();
    let _cache_guard = SearchCacheCleanup;

    let temp = tempfile::tempdir().expect("create hermetic tempdir");
    let home = temp.path().join("fixture_home");
    let config_dir = temp.path().join("config");
    std::fs::create_dir_all(&home).expect("create fixture_home");
    std::fs::create_dir_all(&config_dir).expect("create config_dir");

    let fixture = Arc::new(BddFixtureRuntime::new(BddFixture {
        home_dir: Some(home.to_string_lossy().into_owned()),
        ..BddFixture::default()
    }));
    let _guard = TestFixtureGuard::enter(Arc::clone(&fixture));

    // Build exact required Gate 1 fixtures:
    // 200 synthetic apps (EN + CJK), 50 calc expressions, 200 frecency entries,
    // 200 query history entries, 50 markdown notes, and a warm file search cache.
    let apps_vec = build_synthetic_apps_200();
    let calc_exprs = build_calculator_expressions_50();
    let frecency = seed_frecency_200(&apps_vec);
    let history = seed_query_history(200);
    let notes = seed_markdown_notes(&config_dir, 50);
    assert_eq!(notes.note_counts(), (50, 0));

    let clipboard = Arc::new(ClipboardStore::open_in_memory().expect("in-memory clipboard"));
    let engine = SparkEngine::with_storage(
        AppIndex::from_entries(apps_vec),
        clipboard,
        Arc::new(StaticTriggerCatalog::realistic()),
        &config_dir,
        frecency,
    );

    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("build current-thread runtime");
    rt.block_on(async {
        let _inner_guard = TestFixtureGuard::enter(Arc::clone(&fixture));
        seed_and_warm_files(&home, &engine).await;
    });

    let ctx = SummonContext {
        focused_in_text_input: true,
        frontmost_app: Some("Terminal".to_owned()),
        pin_path: None,
    };

    // Verify all 50 calculator expressions evaluate cleanly through Tier-1 instant search.
    let mut calc_samples = Vec::with_capacity(calc_exprs.len());
    let (_, calc_allocs) = measure_allocs(|| {
        for (expr, expected) in &calc_exprs {
            let t0 = BenchClock::now();
            let resp = engine
                .search_instant_local(expr, 10, &ctx)
                .expect("Tier-1 calculator response");
            calc_samples.push(t0.elapsed());
            assert!(
                resp.items
                    .iter()
                    .any(|i| i.kind == ItemKind::Calculator && i.title.contains(expected)),
                "calc `{expr}` missing `{expected}` in {:?}",
                resp.items
            );
        }
    });
    let calc_stats = LatencyStats::from_durations(calc_samples);

    // Spot-check key Tier-1 semantic invariants before the 100-keystroke timed run.
    let safari_resp = engine
        .search_instant_local("safari", 15, &ctx)
        .expect("safari");
    assert_eq!(safari_resp.items[0].title, "Safari");
    assert!(
        safari_resp
            .items
            .iter()
            .any(|i| i.kind == ItemKind::File && i.title == "safari_latency_profile.md"),
        "warm file cache hit must merge into global Tier-1 results"
    );
    let wechat_resp = engine.search_instant_local("微信", 15, &ctx).expect("微信");
    assert!(wechat_resp.items[0].title.contains("微信"));
    let math_resp = engine
        .search_instant_local("128*42+19", 15, &ctx)
        .expect("128*42+19");
    assert_eq!(math_resp.items[0].kind, ItemKind::Calculator);
    assert!(math_resp.items[0].title.contains("5395"));
    let rg_resp = engine
        .search_instant_local("rg fn", 15, &ctx)
        .expect("rg fn");
    assert!(!rg_resp.items.is_empty());
    let empty_resp = engine.search_instant_local("", 15, &ctx).expect("empty");
    assert_eq!(
        empty_resp.items.first().map(|i| i.id.as_str()),
        Some("empty:cb")
    );
    assert!(!engine.needs_async_tier2("f safari", 15));

    // Warm up one pass so lazy regex/i18n/thread-local buffers settle.
    let keystrokes = build_100_sequential_keystrokes();
    assert_eq!(keystrokes.len(), 100);
    for &ks in &keystrokes {
        let _ = std::hint::black_box(engine.search_instant_local(ks, 15, &ctx));
        let _ = std::hint::black_box(AutosuggestEngine::suggest_at(ks, &history, FIXED_NOW_MS));
    }

    // Deterministic CI-safe ceilings:
    // - Pure lexical/CJK/pinyin/warm-file Tier-1 path (`fast_stats`):
    //   release p99 < 450 µs (< 0.5 ms), debug p99 < 8_000 µs (< 8 ms).
    // - Full mixed 100-keystroke sequence (including Numbat VM clone on math/`rg fn`):
    //   release p50 < 400 µs & p99 < 1_800 µs; debug p50 < 6_000 µs & p99 < 20_000 µs.
    let fast_p99_budget_us = if cfg!(debug_assertions) {
        8_000.0
    } else {
        450.0
    };
    let (p50_budget_us, p99_budget_us) = if cfg!(debug_assertions) {
        (6_000.0, 20_000.0)
    } else {
        (400.0, 1_800.0)
    };

    let rss_before = rss_mib();
    let (ks_stats, ks_allocs, fast_stats) = measure_ci_resilient(p99_budget_us, || {
        let mut ks_samples = Vec::with_capacity(keystrokes.len());
        let mut fast_path_samples = Vec::with_capacity(keystrokes.len());
        let (_, allocs) = measure_allocs(|| {
            for (idx, &ks) in keystrokes.iter().enumerate() {
                let t0 = BenchClock::now();
                let resp = engine
                    .search_instant_local(ks, 15, &ctx)
                    .unwrap_or_else(|| panic!("keystroke #{idx} (`{ks}`) fell out of Tier-1"));
                let ghost = AutosuggestEngine::suggest_at(ks, &history, FIXED_NOW_MS);
                let elapsed = t0.elapsed();
                ks_samples.push(elapsed);
                if is_plain_word_or_trigger_fast_path(ks) {
                    fast_path_samples.push(elapsed);
                }
                assert!(
                    !resp.items.is_empty() && resp.items.len() <= 15,
                    "keystroke #{idx} (`{ks}`) returned {} items",
                    resp.items.len()
                );
                assert_isolated_item_paths(&resp.items, temp.path());
                std::hint::black_box((resp, ghost));
            }
        });
        (
            LatencyStats::from_durations(ks_samples),
            allocs,
            LatencyStats::from_durations(fast_path_samples),
        )
    });
    let rss_after = rss_mib();

    rt.block_on(engine.close());

    eprintln!(
        "[PERF_GATE][gate1::tier1_100_keystrokes] profile={} apps=200 frecency=200 history=200 \
         notes=50 warm_files=true keystrokes={} min_us={:.1} p50_us={:.1} p95_us={:.1} \
         p99_us={:.1} max_us={:.1} mean_us={:.1} fast_p50_us={:.1} fast_p99_us={:.1} \
         allocs_per_key={:.1} reallocs_per_key={:.1} bytes_per_key={:.0} peak_delta_KiB={:.1} \
         net_live_B={} rss_before_mib={:.2} rss_after_mib={:.2}",
        profile_label(),
        ks_stats.count,
        ks_stats.min_us,
        ks_stats.p50_us,
        ks_stats.p95_us,
        ks_stats.p99_us,
        ks_stats.max_us,
        ks_stats.mean_us,
        fast_stats.p50_us,
        fast_stats.p99_us,
        ks_allocs.alloc_calls as f64 / ks_stats.count as f64,
        ks_allocs.realloc_calls as f64 / ks_stats.count as f64,
        ks_allocs.alloc_bytes as f64 / ks_stats.count as f64,
        ks_allocs.peak_live_delta_bytes as f64 / 1_024.0,
        ks_allocs.net_live_bytes,
        rss_before,
        rss_after,
    );
    eprintln!(
        "[PERF_GATE][gate1::tier1_50_calculators] profile={} exprs={} p50_us={:.1} p95_us={:.1} \
         p99_us={:.1} max_us={:.1} mean_us={:.1} allocs_per_expr={:.1} bytes_per_expr={:.0}",
        profile_label(),
        calc_stats.count,
        calc_stats.p50_us,
        calc_stats.p95_us,
        calc_stats.p99_us,
        calc_stats.max_us,
        calc_stats.mean_us,
        calc_allocs.alloc_calls as f64 / calc_stats.count as f64,
        calc_allocs.alloc_bytes as f64 / calc_stats.count as f64,
    );

    assert!(
        fast_stats.p99_us < fast_p99_budget_us,
        "Tier-1 lexical/CJK/warm-file p99 {:.1} µs exceeded {:.1} µs ceiling",
        fast_stats.p99_us,
        fast_p99_budget_us
    );
    assert!(
        ks_stats.p50_us < p50_budget_us,
        "Tier-1 keystroke p50 {:.1} µs exceeded {:.1} µs ceiling",
        ks_stats.p50_us,
        p50_budget_us
    );
    assert!(
        ks_stats.p99_us < p99_budget_us,
        "Tier-1 keystroke p99 {:.1} µs exceeded {:.1} µs ceiling",
        ks_stats.p99_us,
        p99_budget_us
    );
    assert!(
        (ks_allocs.alloc_bytes / ks_stats.count as u64) < 2 * 1024 * 1024,
        "Tier-1 average transient bytes/keystroke {} exceeded 2 MiB budget",
        ks_allocs.alloc_bytes / ks_stats.count as u64
    );
    assert!(
        ks_allocs.net_live_bytes <= 4_096,
        "Tier-1 keystroke loop retained {} live bytes (heap leak)",
        ks_allocs.net_live_bytes
    );
}
