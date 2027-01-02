//! Gate 3: Warm Pinyin lookup, `NotesStore` search across 100 notes, and `AppIndex` burst stability.

use std::path::Path;
use std::sync::Arc;

use spark_core::apps::AppIndex;
use spark_core::bdd_fixture::{BddFixture, BddFixtureRuntime, TestFixtureGuard};
use spark_core::engine::FrecencyStore;
use spark_core::{
    AsyncClose, ClipboardStore, DummyPluginProvider, ItemKind, SparkEngine, SummonContext,
    clear_search_cache,
};

use crate::fixtures::{build_synthetic_apps_200, seed_and_warm_files, seed_markdown_notes};
use crate::metrics::{
    BenchClock, LatencyStats, acquire_bench_lock, measure_allocs, measure_ci_resilient,
    profile_label, rss_mib,
};

struct CacheResetGuard;

impl Drop for CacheResetGuard {
    fn drop(&mut self) {
        clear_search_cache();
    }
}

fn assert_hermetic_path(path_str: &str, temp_root: &Path) {
    let ok = Path::new(path_str).starts_with(temp_root) || path_str.starts_with("/opt/spark-perf/");
    assert!(
        ok,
        "non-hermetic host path leaked into search results: {path_str}"
    );
}

#[test]
fn gate3_warm_pinyin_100_notes_search_and_app_index_burst_stability() {
    let _serial = acquire_bench_lock();
    clear_search_cache();
    let _cleanup = CacheResetGuard;

    let temp = tempfile::tempdir().expect("create isolated tempdir");
    let home = temp.path().join("fixture_home");
    let cfg = temp.path().join("config");
    std::fs::create_dir_all(&home).expect("create fixture_home");
    std::fs::create_dir_all(&cfg).expect("create config dir");

    let fixture = Arc::new(BddFixtureRuntime::new(BddFixture {
        home_dir: Some(home.to_string_lossy().into_owned()),
        ..BddFixture::default()
    }));
    let _guard = TestFixtureGuard::enter(Arc::clone(&fixture));

    // 1. Warm Pinyin Lookup (Apps + Warm Files in Tier-1)
    let app_entries = build_synthetic_apps_200();
    let app_index = AppIndex::from_entries(app_entries.clone());
    let clipboard = Arc::new(ClipboardStore::open_in_memory().expect("in-memory clipboard"));
    let engine = SparkEngine::with_storage(
        AppIndex::from_entries(app_entries),
        clipboard,
        Arc::new(DummyPluginProvider),
        &cfg,
        FrecencyStore::in_memory(),
    );

    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("build current-thread runtime");
    rt.block_on(async {
        let _inner_guard = TestFixtureGuard::enter(Arc::clone(&fixture));
        seed_and_warm_files(&home, &engine).await;
    });

    let pinyin_cases: &[(&str, &str)] = &[
        ("weixin", "微信"),
        ("wx", "微信"),
        ("feishuyun", "飞书云文档"),
        ("fsywd", "飞书云文档"),
        ("qiyeweixin", "企业微信"),
        ("qywx", "企业微信"),
        ("wangyiyun", "网易云音乐"),
        ("wyyy", "网易云音乐"),
        ("chongqingyinhang", "重庆银行"),
        ("cqyh", "重庆银行"),
        ("hangzhang", "行长审批"),
        ("xzsp", "行长审批"),
        ("chengzhang", "成长计划"),
        ("czjh", "成长计划"),
        ("WeiXin", "微信"),
    ];

    for &(query, expected_sub) in pinyin_cases {
        let hits = app_index.search(query, 10);
        assert!(
            hits.iter().any(|item| item.title.contains(expected_sub)),
            "pinyin query `{query}` missed `{expected_sub}`: {:?}",
            hits.iter().map(|h| &h.title).collect::<Vec<_>>()
        );
    }

    let ctx = SummonContext::default();
    for (file_q, expected_file) in [
        ("wxjg", "微信架构设计_2027.md"),
        ("fsjd", "飞书季度规划_2027.pdf"),
        ("cqcw", "重庆财务报表_2027.xlsx"),
        ("xmlcb", "项目里程碑_路线图.md"),
    ] {
        assert!(
            !engine.needs_async_tier2(file_q, 10),
            "warm pinyin file query `{file_q}` must stay in Tier-1"
        );
        let resp = engine
            .search_instant_local(file_q, 10, &ctx)
            .expect("warm pinyin file Tier-1 response");
        assert!(
            resp.items
                .iter()
                .any(|i| i.kind == ItemKind::File && i.title == expected_file),
            "warm pinyin file query `{file_q}` missed `{expected_file}`"
        );
        for item in &resp.items {
            if let Some(p) = item.path.as_deref() {
                assert_hermetic_path(p, temp.path());
            }
        }
    }

    let pinyin_p99_budget_us = if cfg!(debug_assertions) {
        6_000.0
    } else {
        400.0
    };
    let notes_p99_budget_us = if cfg!(debug_assertions) {
        45_000.0
    } else {
        15_000.0
    };
    let burst_p99_budget_us = if cfg!(debug_assertions) {
        6_000.0
    } else {
        400.0
    };

    let (pinyin_stats, pinyin_allocs, ()) = measure_ci_resilient(pinyin_p99_budget_us, || {
        let mut samples = Vec::with_capacity(150);
        let (_, allocs) = measure_allocs(|| {
            for step in 0..150_usize {
                let (q, _) = pinyin_cases[step % pinyin_cases.len()];
                let t0 = BenchClock::now();
                let hits = app_index.search(q, 10);
                samples.push(t0.elapsed());
                assert!(!hits.is_empty());
                std::hint::black_box(hits);
            }
        });
        (LatencyStats::from_durations(samples), allocs, ())
    });

    // 2. NotesStore Search / Filter across 100 Markdown Notes
    let notes_store = seed_markdown_notes(&cfg, 100);
    let all_notes = notes_store
        .list_notes(None, None)
        .expect("list all 100 notes");
    assert_eq!(all_notes.len(), 100);
    assert!(all_notes[..4].iter().all(|n| n.pinned));
    assert!(all_notes[4..].iter().all(|n| !n.pinned));

    let note_queries: &[(Option<&str>, Option<&str>)] = &[
        (Some("微信"), None),
        (Some("wx"), None),
        (Some("feishu"), None),
        (Some("cq"), None),
        (Some("SLG"), None),
        (Some("Latency"), Some("#perf")),
        (Some("Roadmap"), Some("work/q1")),
        (Some("#arch/latency"), None),
        (None, Some("#cjk")),
        (None, None),
    ];

    let (notes_stats, notes_allocs, ()) = measure_ci_resilient(notes_p99_budget_us, || {
        let mut samples = Vec::with_capacity(60);
        let (_, allocs) = measure_allocs(|| {
            for step in 0..60_usize {
                let (q, tag) = note_queries[step % note_queries.len()];
                let t0 = BenchClock::now();
                let found = notes_store.list_notes(q, tag).expect("search 100 notes");
                samples.push(t0.elapsed());
                assert!(
                    !found.is_empty(),
                    "note filter ({q:?}, {tag:?}) returned empty"
                );
                let first_unpinned = found.iter().position(|n| !n.pinned).unwrap_or(found.len());
                assert!(
                    found[first_unpinned..].iter().all(|n| !n.pinned),
                    "pinned ordering violated for ({q:?}, {tag:?})"
                );
                std::hint::black_box(found);
            }
        });
        (LatencyStats::from_durations(samples), allocs, ())
    });

    // 3. AppIndex::search Burst Typing Stability (1,000 sequential + 4-thread concurrent)
    let burst_queries: &[&str] = &[
        "s", "sa", "saf", "safa", "safar", "safari", "v", "vs", "vsc", "微", "微信", "w", "wx",
        "weixin", "cqyh", "xzsp", "r", "rg", "RustSt", "KubCon", "🚀", "",
    ];
    let baseline: Vec<Vec<(String, i64)>> = burst_queries
        .iter()
        .map(|q| {
            app_index
                .search(q, 10)
                .into_iter()
                .map(|i| (i.id, i.score))
                .collect()
        })
        .collect();

    let rss_before = rss_mib();
    let burst_len = 1_000_usize;
    let (burst_stats, burst_allocs, ()) = measure_ci_resilient(burst_p99_budget_us, || {
        let mut samples = Vec::with_capacity(burst_len);
        let (_, allocs) = measure_allocs(|| {
            for step in 0..burst_len {
                let q = burst_queries[step % burst_queries.len()];
                let t0 = BenchClock::now();
                let hits = app_index.search(q, 10);
                samples.push(t0.elapsed());
                for item in &hits {
                    if let Some(p) = item.path.as_deref() {
                        assert_hermetic_path(p, temp.path());
                    }
                }
                std::hint::black_box(hits);
            }
        });
        (LatencyStats::from_durations(samples), allocs, ())
    });

    std::thread::scope(|scope| {
        for worker in 0..4_usize {
            let idx_ref = &app_index;
            let base_ref = &baseline;
            scope.spawn(move || {
                for step in 0..150_usize {
                    let slot = (worker * 7 + step) % burst_queries.len();
                    let actual: Vec<(String, i64)> = idx_ref
                        .search(burst_queries[slot], 10)
                        .into_iter()
                        .map(|i| (i.id, i.score))
                        .collect();
                    assert_eq!(&actual, &base_ref[slot], "concurrent AppIndex drift");
                }
            });
        }
    });

    let rss_after = rss_mib();
    let rss_delta = (rss_after - rss_before).max(0.0);
    rt.block_on(engine.close());

    eprintln!(
        "[PERF_GATE][gate3::pinyin] profile={} apps=200 ops={} p50_us={:.1} p95_us={:.1} \
         p99_us={:.1} max_us={:.1} allocs_per_op={:.1} bytes_per_op={:.0} net_live_B={}",
        profile_label(),
        pinyin_stats.count,
        pinyin_stats.p50_us,
        pinyin_stats.p95_us,
        pinyin_stats.p99_us,
        pinyin_stats.max_us,
        pinyin_allocs.alloc_calls as f64 / pinyin_stats.count as f64,
        pinyin_allocs.alloc_bytes as f64 / pinyin_stats.count as f64,
        pinyin_allocs.net_live_bytes,
    );
    eprintln!(
        "[PERF_GATE][gate3::notes_100] profile={} notes=100 ops={} p50_us={:.1} p95_us={:.1} \
         p99_us={:.1} max_us={:.1} allocs_per_op={:.1} bytes_per_op={:.0}",
        profile_label(),
        notes_stats.count,
        notes_stats.p50_us,
        notes_stats.p95_us,
        notes_stats.p99_us,
        notes_stats.max_us,
        notes_allocs.alloc_calls as f64 / notes_stats.count as f64,
        notes_allocs.alloc_bytes as f64 / notes_stats.count as f64,
    );
    eprintln!(
        "[PERF_GATE][gate3::app_burst] profile={} apps=200 keystrokes={} p50_us={:.1} p95_us={:.1} \
         p99_us={:.1} max_us={:.1} allocs_per_key={:.1} bytes_per_key={:.0} \
         net_live_B={} rss_before_mib={:.2} rss_after_mib={:.2} rss_delta_mib={:.2}",
        profile_label(),
        burst_stats.count,
        burst_stats.p50_us,
        burst_stats.p95_us,
        burst_stats.p99_us,
        burst_stats.max_us,
        burst_allocs.alloc_calls as f64 / burst_len as f64,
        burst_allocs.alloc_bytes as f64 / burst_len as f64,
        burst_allocs.net_live_bytes,
        rss_before,
        rss_after,
        rss_delta,
    );

    assert!(
        pinyin_stats.p99_us < pinyin_p99_budget_us,
        "warm pinyin p99 {:.1} µs exceeded {:.1} µs",
        pinyin_stats.p99_us,
        pinyin_p99_budget_us
    );
    assert!(
        notes_stats.p99_us < notes_p99_budget_us,
        "NotesStore 100-note search p99 {:.1} µs exceeded {:.1} µs",
        notes_stats.p99_us,
        notes_p99_budget_us
    );
    assert!(
        burst_stats.p99_us < burst_p99_budget_us,
        "AppIndex 1,000-keystroke burst p99 {:.1} µs exceeded {:.1} µs",
        burst_stats.p99_us,
        burst_p99_budget_us
    );
    assert!(
        burst_allocs.net_live_bytes <= 4_096,
        "AppIndex thread-local scratch buffer leaked {} live bytes across 1,000 keystrokes",
        burst_allocs.net_live_bytes
    );
    assert!(
        rss_delta < 16.0,
        "AppIndex burst RSS grew by {rss_delta:.2} MiB (memory blowup)"
    );
}
