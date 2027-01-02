//! Multi-threaded toggle and read stress test for `WasmPluginHost::cached_static_triggers()`.

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Barrier};
use std::time::Instant;

use spark_core::AsyncClose;
use spark_plugin_host::WasmPluginHost;

fn plugins_root() -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    dir.canonicalize().unwrap_or(dir).join("../../plugins")
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "stress test — run on CI via -- --ignored"]
async fn concurrent_host_cached_static_triggers_toggle_storm() {
    let raw = std::env::var("SPARK_STRESS_SCALE").unwrap_or_default();
    let full = match raw.trim().to_ascii_lowercase().as_str() {
        "full" | "high" | "1" => true,
        "ci" | "fast" | "0" => false,
        _ => !cfg!(debug_assertions),
    };
    let (label, workers, iters) = if full {
        ("full", 12usize, 1_500usize)
    } else {
        ("ci", 6, 400)
    };

    let temp = tempfile::tempdir().expect("isolated tempdir");
    let host = Arc::new(
        WasmPluginHost::new(
            vec![plugins_root()],
            temp.path().join("cache"),
            temp.path().join("data"),
        )
        .expect("build WasmPluginHost"),
    );

    let baseline = host.cached_static_triggers();
    let baseline_hit = host.cached_static_triggers();
    assert!(
        Arc::ptr_eq(&baseline, &baseline_hit),
        "WasmPluginHost must share cached Arc"
    );
    assert!(!baseline.is_empty());
    let baseline_len = baseline.len();

    let targets = [
        "ai",
        "devtools",
        "emoji",
        "snippets",
        "quicklinks",
        "color-picker",
    ];
    let barrier = Arc::new(Barrier::new(workers));
    let toggled_cycles = AtomicUsize::new(0);
    let start = Instant::now();

    std::thread::scope(|scope| {
        for worker in 0..workers {
            let host = Arc::clone(&host);
            let barrier = Arc::clone(&barrier);
            let cycles_ref = &toggled_cycles;
            scope.spawn(move || {
                barrier.wait();
                for step in 0..iters {
                    if worker == 0 && step.is_multiple_of(15) {
                        let tick = step / 15;
                        let target = targets[(tick / 2) % targets.len()];
                        if tick.is_multiple_of(2) {
                            host.set_enabled(target, false);
                            assert!(!host.is_enabled(target));
                        } else {
                            host.clear_override(target);
                            assert!(host.is_enabled(target));
                            cycles_ref.fetch_add(1, Ordering::Relaxed);
                        }
                    } else {
                        let triggers = host.cached_static_triggers();
                        assert!(!triggers.is_empty() && triggers.len() <= baseline_len);
                        assert!(
                            triggers.iter().any(|m| m.plugin_id == "hash-tools"),
                            "untouched plugin must remain present"
                        );
                        for pair in triggers.windows(2) {
                            assert!(
                                pair[0].plugin_id <= pair[1].plugin_id,
                                "cached triggers must stay sorted by plugin_id"
                            );
                        }
                    }
                }
            });
        }
    });

    assert!(
        toggled_cycles.load(Ordering::Relaxed) >= targets.len(),
        "every target plugin must complete a disable/restore cycle"
    );
    for target in targets {
        host.clear_override(target);
    }
    let restored = host.cached_static_triggers();
    assert_eq!(restored.as_slice(), baseline.as_slice());

    let total_ops = workers * iters;
    let elapsed = start.elapsed();
    eprintln!(
        "[STRESS][spark-plugin-host::triggers_cache] scale={} workers={} ops={} cycles={} elapsed_ms={:.2} ops_per_sec={:.0}",
        label,
        workers,
        total_ops,
        toggled_cycles.load(Ordering::Relaxed),
        elapsed.as_secs_f64() * 1_000.0,
        total_ops as f64 / elapsed.as_secs_f64().max(1e-9),
    );
    host.close().await;
}
