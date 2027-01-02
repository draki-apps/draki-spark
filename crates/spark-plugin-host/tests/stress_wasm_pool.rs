//! Concurrent multi-thread Wasmtime component pool and rapid cancellation storm stress suite.

mod stress_wasm_fixtures;

use std::cell::RefCell;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use spark_core::bdd_fixture::{BddFixture, BddFixtureRuntime, TestFixtureGuard};
use spark_core::{AsyncClose, AsyncPluginProvider};
use spark_plugin_host::WasmPluginHost;
use stress_wasm_fixtures::{SPECS, WasmStressScale, pct_ms, plugins_root, rss_mib, seed_config};
use tokio::sync::Barrier;
use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;

thread_local! {
    static WORKER_FIXTURE: RefCell<Option<TestFixtureGuard>> = const { RefCell::new(None) };
}

#[test]
#[ignore = "stress test — run on CI via -- --ignored"]
fn concurrent_wasm_plugin_pool_and_cancellation_storm() {
    let scale = WasmStressScale::from_env();
    let temp = tempfile::tempdir().expect("tempdir");
    let config_dir = temp.path().join("config");
    let home_dir = temp.path().join("home");
    std::fs::create_dir_all(&config_dir).expect("config dir");
    std::fs::create_dir_all(&home_dir).expect("home dir");
    seed_config(&config_dir);

    let fixture = Arc::new(BddFixtureRuntime::new(BddFixture {
        home_dir: Some(home_dir.to_string_lossy().into_owned()),
        picked_color: Some("#EC4899".to_owned()),
        ..BddFixture::default()
    }));
    let _main_guard = TestFixtureGuard::enter(Arc::clone(&fixture));
    let rt_fixture = Arc::clone(&fixture);
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(8)
        .enable_all()
        .on_thread_start(move || {
            let guard = TestFixtureGuard::enter(Arc::clone(&rt_fixture));
            WORKER_FIXTURE.with(|slot| *slot.borrow_mut() = Some(guard));
        })
        .on_thread_stop(|| {
            WORKER_FIXTURE.with(|slot| *slot.borrow_mut() = None);
        })
        .build()
        .expect("build hermetic wasm stress runtime");

    rt.block_on(async move {
        let host = Arc::new(
            WasmPluginHost::new(
                vec![plugins_root()],
                temp.path().join("wasm-cache"),
                temp.path().join("plugin-data"),
            )
            .expect("build WasmPluginHost"),
        );
        host.set_config_dir(config_dir);

        let loaded: Vec<String> = host.loaded_manifests().into_iter().map(|m| m.id).collect();
        for id in [
            "ai",
            "case-converter",
            "color-picker",
            "devtools",
            "emoji",
            "hash-tools",
            "jwt-cert",
            "quicklinks",
            "snippets",
        ] {
            assert!(
                loaded.iter().any(|x| x == id),
                "missing `{id}` in {loaded:?}"
            );
        }

        let cold_barrier = Arc::new(Barrier::new(scale.workers));
        let cancelled = Arc::new(AtomicUsize::new(0));
        let completed = Arc::new(AtomicUsize::new(0));
        let cold_t0 = Instant::now();
        let mut cold_set = JoinSet::new();

        for worker in 0..scale.workers {
            let (host, barrier) = (Arc::clone(&host), Arc::clone(&cold_barrier));
            let (cancelled, completed) = (Arc::clone(&cancelled), Arc::clone(&completed));
            cold_set.spawn(async move {
                let spec = SPECS[worker % SPECS.len()];
                let ctx = spec.build_context(worker as u64 + 1);
                barrier.wait().await;
                if worker.is_multiple_of(2) {
                    let token = CancellationToken::new();
                    let child = token.child_token();
                    let killer = tokio::spawn(async move {
                        tokio::task::yield_now().await;
                        token.cancel();
                    });
                    let items = host.query(ctx, child).await;
                    if !items.is_empty() {
                        spec.verify_items(&items);
                    }
                    killer.await.expect("killer");
                    cancelled.fetch_add(1, Ordering::Relaxed);
                } else {
                    spec.verify_items(&host.query(ctx, CancellationToken::new()).await);
                    completed.fetch_add(1, Ordering::Relaxed);
                }
            });
        }
        tokio::time::timeout(Duration::from_secs(30), async {
            while let Some(res) = cold_set.join_next().await {
                res.expect("cold OnceCell task panicked");
            }
        })
        .await
        .expect("cold OnceCell storm deadlocked");
        let cold_dur = cold_t0.elapsed();

        let rss_post_jit = rss_mib();
        let storm_barrier = Arc::new(Barrier::new(scale.workers));
        let mut storm_set = JoinSet::new();
        let storm_t0 = Instant::now();

        for worker in 0..scale.workers {
            let (host, barrier) = (Arc::clone(&host), Arc::clone(&storm_barrier));
            let (cancelled, completed) = (Arc::clone(&cancelled), Arc::clone(&completed));
            storm_set.spawn(async move {
                let mut samples = Vec::with_capacity(scale.iters_per_worker);
                barrier.wait().await;
                for iter in 0..scale.iters_per_worker {
                    let seq = worker * scale.iters_per_worker + iter;
                    let spec = SPECS[(worker + iter) % SPECS.len()];
                    let ctx = spec.build_context(seq as u64 + 100);
                    match seq % 4 {
                        0 => {
                            let pre = CancellationToken::new();
                            pre.cancel();
                            assert!(host.query(ctx, pre).await.is_empty());
                            cancelled.fetch_add(1, Ordering::Relaxed);
                        }
                        1 => {
                            let token = CancellationToken::new();
                            let child = token.child_token();
                            let yields = (seq % 4) + 1;
                            let killer = tokio::spawn(async move {
                                for _ in 0..yields {
                                    tokio::task::yield_now().await;
                                }
                                token.cancel();
                            });
                            let items = host.query(ctx, child).await;
                            if !items.is_empty() {
                                spec.verify_items(&items);
                            }
                            killer.await.expect("yield killer");
                            cancelled.fetch_add(1, Ordering::Relaxed);
                        }
                        _ => {
                            let q0 = Instant::now();
                            let items = host.query(ctx, CancellationToken::new()).await;
                            samples.push(q0.elapsed());
                            spec.verify_items(&items);
                            if worker == 0 && iter.is_multiple_of(4) {
                                let out = host
                                    .execute(
                                        "ai",
                                        "set_default_model",
                                        "o3",
                                        CancellationToken::new(),
                                    )
                                    .await
                                    .expect("serialized ai execute");
                                let toast = out.toast.as_deref().expect("ai toast");
                                assert!(
                                    toast.contains("Default AI model set to")
                                        && toast.to_ascii_lowercase().contains("o3"),
                                    "unexpected ai toast: {toast}"
                                );
                            }
                            completed.fetch_add(1, Ordering::Relaxed);
                        }
                    }
                }
                samples
            });
        }

        let mut latencies = Vec::new();
        tokio::time::timeout(Duration::from_secs(45), async {
            while let Some(res) = storm_set.join_next().await {
                latencies.extend(res.expect("WASM storm worker panicked"));
            }
        })
        .await
        .expect("WASM storm deadlocked");
        let storm_dur = storm_t0.elapsed();

        let unknown_plug = host
            .execute("nonexistent-plugin", "noop", "", CancellationToken::new())
            .await
            .expect_err("unknown plugin must error");
        assert!(unknown_plug.to_string().contains("unknown plugin"));
        let pre_cancel = CancellationToken::new();
        pre_cancel.cancel();
        let cancel_err = host
            .execute("ai", "set_default_model", "o3", pre_cancel)
            .await
            .expect_err("pre-cancelled execute must error");
        assert!(cancel_err.to_string().contains("canceled"));

        let kv_race_errs = Arc::new(AtomicUsize::new(0));
        let kv_barrier = Arc::new(Barrier::new(8));
        let mut kv_set = JoinSet::new();
        for worker in 0..8usize {
            let (host, barrier, errs) = (
                Arc::clone(&host),
                Arc::clone(&kv_barrier),
                Arc::clone(&kv_race_errs),
            );
            kv_set.spawn(async move {
                barrier.wait().await;
                for step in 0..6 {
                    let model = if (worker + step).is_multiple_of(2) {
                        "o3"
                    } else {
                        "gpt-5"
                    };
                    if host
                        .execute("ai", "set_default_model", model, CancellationToken::new())
                        .await
                        .is_err()
                    {
                        errs.fetch_add(1, Ordering::Relaxed);
                    }
                }
            });
        }
        while let Some(res) = kv_set.join_next().await {
            res.expect("KV race probe task panicked");
        }
        let recovered = host
            .execute("ai", "set_default_model", "o3", CancellationToken::new())
            .await
            .expect("single-writer ai execute recovery");
        assert!(recovered.toast.as_deref().is_some_and(|t| t.contains("o3")));

        host.close().await;
        let rss_end = rss_mib();
        let rss_delta = (rss_end - rss_post_jit).max(0.0);

        latencies.sort_unstable();
        let (p50, p95, p99) = (
            pct_ms(&latencies, 50),
            pct_ms(&latencies, 95),
            pct_ms(&latencies, 99),
        );
        let max_ms = latencies.last().copied().unwrap_or_default().as_secs_f64() * 1_000.0;
        let warm_iters = scale.workers * scale.iters_per_worker;
        let total_iters = warm_iters + scale.workers;
        assert_eq!(
            completed.load(Ordering::Relaxed) + cancelled.load(Ordering::Relaxed),
            total_iters
        );
        let rate = warm_iters as f64 / storm_dur.as_secs_f64().max(1e-9);

        eprintln!(
            "[STRESS][spark-plugin-host::wasm_pool] scale={} plugins={} workers={} total_iters={} \
             completed={} cancelled={} unsync_kv_race_errs={} cold_compile_ms={:.2} storm_ms={:.2} \
             p50_ms={:.3} p95_ms={:.3} p99_ms={:.3} max_ms={:.3} iter_per_sec={:.1} \
             rss_post_jit_mib={:.2} rss_end_mib={:.2} rss_delta_mib={:.2}",
            scale.label,
            loaded.len(),
            scale.workers,
            total_iters,
            completed.load(Ordering::Relaxed),
            cancelled.load(Ordering::Relaxed),
            kv_race_errs.load(Ordering::Relaxed),
            cold_dur.as_secs_f64() * 1_000.0,
            storm_dur.as_secs_f64() * 1_000.0,
            p50,
            p95,
            p99,
            max_ms,
            rate,
            rss_post_jit,
            rss_end,
            rss_delta,
        );
        assert!(
            p95 <= scale.max_p95_ms,
            "WASM p95 {p95:.2}ms > {:.2}ms",
            scale.max_p95_ms
        );
        assert!(
            rss_delta <= scale.max_rss_delta_mib,
            "RSS grew {rss_delta:.2} MiB > {:.2} MiB",
            scale.max_rss_delta_mib
        );
    });
}
