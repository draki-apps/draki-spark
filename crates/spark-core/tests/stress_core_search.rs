//! Headless high-scale indexing and fuzzy-search latency stress suite for `spark-core`.

mod stress_core_fixtures;

use std::cell::RefCell;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use spark_core::apps::AppIndex;
use spark_core::bdd_fixture::{BddFixture, BddFixtureRuntime, TestFixtureGuard};
use spark_core::{
    AsyncClose, ItemKind, SparkEngine, SummonContext, TriggerKind, clear_search_cache,
};
use stress_core_fixtures::{StressScale, build_apps, seed_catalog, seed_clipboard};

thread_local! {
    static WORKER_FIXTURE: RefCell<Option<TestFixtureGuard>> = const { RefCell::new(None) };
}

struct SearchCacheCleanup;

impl Drop for SearchCacheCleanup {
    fn drop(&mut self) {
        clear_search_cache();
    }
}

fn query_for(step: usize, s: StressScale) -> (String, bool) {
    let kinds = ["Studio", "Console", "Inspector", "Navigator", "Toolkit"];
    match step % 10 {
        0 => {
            let idx = (step * 17) % s.apps;
            let q = if idx.is_multiple_of(10) {
                format!("app{idx:04}")
            } else {
                format!("SparkBench {} {idx:04}", kinds[idx % kinds.len()])
            };
            (q, false)
        }
        1 => ("飞书".to_owned(), false),
        2 => ("feishu".to_owned(), false),
        3 => (format!("token_{:04}", (step * 13) % s.apps), false),
        4 => {
            let idx = (step * 29) % s.clipboard_rows.saturating_sub(1_000).max(1);
            let prefix = if idx.is_multiple_of(8) {
                "飞书剪贴板记录"
            } else {
                "clip_payload"
            };
            (format!("cb {prefix}_{idx:05}"), true)
        }
        5 => (format!("ql ql{:04}", (step * 7) % s.quicklinks), false),
        6 => (format!("snip snip{:04}", (step * 11) % s.snippets), true),
        7 => {
            if step.is_multiple_of(20) {
                (String::new(), step.is_multiple_of(40))
            } else {
                let m_idx = (step * 19) % s.marks;
                (format!("mk target_{m_idx:04}"), false)
            }
        }
        8 => (
            if step.is_multiple_of(16) {
                "(1024 * 64) + 512".to_owned()
            } else {
                "^fn\\s+bench_[0-9]+$".to_owned()
            },
            false,
        ),
        _ => (
            if step.is_multiple_of(18) {
                "~/workspace/".to_owned()
            } else {
                "f mod_bench_0".to_owned()
            },
            false,
        ),
    }
}

fn pct_ms(sorted: &[Duration], n: usize) -> f64 {
    sorted
        .get(((sorted.len() - 1) * n) / 100)
        .copied()
        .unwrap_or_default()
        .as_secs_f64()
        * 1_000.0
}

fn rss_mib() -> f64 {
    if let Ok(status) = std::fs::read_to_string("/proc/self/status")
        && let Some(kib) = status
            .lines()
            .find_map(|line| line.strip_prefix("VmRSS:"))
            .and_then(|rest| rest.split_whitespace().next())
            .and_then(|num| num.parse::<f64>().ok())
    {
        return kib / 1_024.0;
    }
    std::process::Command::new("ps")
        .args(["-o", "rss=", "-p", &std::process::id().to_string()])
        .output()
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .and_then(|s| s.trim().parse::<f64>().ok())
        .map(|kib| kib / 1_024.0)
        .unwrap_or(0.0)
}

#[test]
#[ignore = "stress test — run on CI via -- --ignored"]
fn high_scale_indexing_and_fuzzy_search_latency_stress() {
    clear_search_cache();
    let _cache_cleanup = SearchCacheCleanup;
    let scale = StressScale::from_env();
    let temp = tempfile::tempdir().expect("tempdir");

    let fixture = Arc::new(BddFixtureRuntime::new(BddFixture {
        home_dir: Some(temp.path().join("home").to_string_lossy().into_owned()),
        ..BddFixture::default()
    }));
    let _main_guard = TestFixtureGuard::enter(Arc::clone(&fixture));
    let rt_fixture = Arc::clone(&fixture);
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(4)
        .enable_all()
        .on_thread_start(move || {
            let guard = TestFixtureGuard::enter(Arc::clone(&rt_fixture));
            WORKER_FIXTURE.with(|slot| *slot.borrow_mut() = Some(guard));
        })
        .on_thread_stop(|| {
            WORKER_FIXTURE.with(|slot| *slot.borrow_mut() = None);
        })
        .build()
        .expect("build hermetic multi-thread runtime");

    let rss_before = rss_mib();
    let idx_t0 = Instant::now();
    let apps = AppIndex::from_entries(build_apps(scale.apps));
    assert_eq!(apps.entries().len(), scale.apps);
    let (clipboard, clip_probe) = seed_clipboard(&temp.path().join("clipboard.db"), scale);
    let (catalog, upsert_probe) = seed_catalog(temp.path(), scale);
    let engine = SparkEngine::with_apps(apps, clipboard, Arc::new(catalog));
    let idx_dur = idx_t0.elapsed();

    let (mut samples, run_dur) = rt.block_on(async {
        let calc = engine.search("(1024 * 64) + 512", 10).await;
        assert!(
            calc.items
                .iter()
                .any(|i| i.title.contains("66048") || i.subtitle.contains("66048"))
        );
        let cjk = engine.search("飞书", 10).await;
        assert!(cjk.items.iter().any(|i| i.title.contains("飞书")));
        let py = engine.search("feishu", 10).await;
        assert!(
            py.items
                .iter()
                .any(|i| i.kind == ItemKind::Application && i.title.contains("飞书"))
        );
        let clip = engine.search("cb clip_payload_00001", 10).await;
        assert!(
            clip.items
                .iter()
                .any(|i| i.title.contains("clip_payload_00001"))
        );
        let mark = engine.search("mk target_0010", 10).await;
        assert!(
            mark.items
                .iter()
                .any(|i| i.subtitle.contains("target_0010"))
        );
        let files = engine.search("f mod_bench_0", 20).await;
        assert_eq!(
            files.trigger_badge.as_ref().map(|b| b.kind),
            Some(TriggerKind::Files)
        );
        assert!(
            files.items.iter().any(|i| {
                i.kind == ItemKind::File
                    && i.title.starts_with("mod_bench_0")
                    && i.path
                        .as_deref()
                        .is_some_and(|p| Path::new(p).starts_with(temp.path()))
            }),
            "file search must stay inside isolated fixture home: {:?}",
            files.items
        );
        let browse = engine.search("~/workspace/", 20).await;
        assert!(
            browse
                .items
                .iter()
                .any(|i| i.title.starts_with("mod_bench_"))
        );
        let empty = engine
            .search_with_context(
                "",
                10,
                &SummonContext {
                    focused_in_text_input: true,
                    frontmost_app: None,
                    pin_path: None,
                },
            )
            .await;
        assert_eq!(empty.items.first().map(|i| i.id.as_str()), Some("empty:cb"));

        let mut vec = Vec::with_capacity(scale.queries);
        let t0 = Instant::now();
        for step in 0..scale.queries {
            let (raw, in_text) = query_for(step, scale);
            let ctx = SummonContext {
                focused_in_text_input: in_text,
                frontmost_app: Some("Terminal".to_owned()),
                pin_path: None,
            };
            let q0 = Instant::now();
            let resp = engine.search_with_context(&raw, 20, &ctx).await;
            vec.push(q0.elapsed());
            assert!(
                !resp.items.is_empty() && resp.items.len() <= 20,
                "query `{raw}` (step {step}) returned {} items",
                resp.items.len()
            );
            if step % 10 == 4 {
                assert_eq!(
                    resp.trigger_badge.as_ref().map(|b| b.kind),
                    Some(TriggerKind::Clipboard)
                );
                assert!(resp.items.iter().all(|i| i.kind == ItemKind::Clipboard));
            } else if step % 10 == 9 {
                assert_eq!(
                    resp.trigger_badge.as_ref().map(|b| b.kind),
                    Some(TriggerKind::Files)
                );
            }
            if step.is_multiple_of(25)
                && let Some(first) = resp.items.first()
            {
                engine.record_activation(&raw, &first.id);
            }
        }
        let elapsed = t0.elapsed();
        engine.close().await;
        (vec, elapsed)
    });

    samples.sort_unstable();
    let (p50, p95, p99) = (
        pct_ms(&samples, 50),
        pct_ms(&samples, 95),
        pct_ms(&samples, 99),
    );
    let max_ms = samples.last().copied().unwrap_or_default().as_secs_f64() * 1_000.0;
    let qps = scale.queries as f64 / run_dur.as_secs_f64().max(1e-9);
    let rss_after = rss_mib();

    eprintln!(
        "[STRESS][spark-core::search] scale={} apps={} clips={} marks={} ql={} snip={} queries={} \
         index_ms={:.2} clip_record_probe_ms={:.2} upsert_probe_ms={:.2} \
         p50_ms={:.3} p95_ms={:.3} p99_ms={:.3} max_ms={:.3} qps={:.1} rss_before_mib={:.2} rss_after_mib={:.2}",
        scale.label,
        scale.apps,
        scale.clipboard_rows,
        scale.marks,
        scale.quicklinks,
        scale.snippets,
        scale.queries,
        idx_dur.as_secs_f64() * 1_000.0,
        clip_probe.as_secs_f64() * 1_000.0,
        upsert_probe.as_secs_f64() * 1_000.0,
        p50,
        p95,
        p99,
        max_ms,
        qps,
        rss_before,
        rss_after,
    );
    assert!(
        p95 <= scale.max_p95_ms,
        "p95 {p95:.2}ms > {:.2}ms",
        scale.max_p95_ms
    );
    assert!(
        p99 <= scale.max_p99_ms,
        "p99 {p99:.2}ms > {:.2}ms",
        scale.max_p99_ms
    );
}
