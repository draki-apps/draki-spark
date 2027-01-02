//! Multi-threaded concurrency stress tests for `FileBuffer` and `cached_static_triggers()`.

use std::collections::HashSet;
use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Barrier, Mutex};
use std::time::Instant;

use spark_core::apps::AppIndex;
use spark_core::file_buffer::{BufferChange, BufferToggle, FileBuffer, MAX_BUFFERED_FILES};
use spark_core::{
    AsyncClose, AsyncPluginProvider, ClipboardStore, PluginActionOutcome, PluginTriggerMeta,
    QueryContext, SearchItem, SparkEngine, TriggerKind,
};
use tokio_util::sync::CancellationToken;

#[derive(Clone, Copy)]
struct Scale {
    label: &'static str,
    threads: usize,
    buffer_ops: usize,
    trigger_ops: usize,
}

impl Scale {
    fn from_env() -> Self {
        let raw = std::env::var("SPARK_STRESS_SCALE").unwrap_or_default();
        let full = match raw.trim().to_ascii_lowercase().as_str() {
            "full" | "high" | "1" => true,
            "ci" | "fast" | "0" => false,
            _ => !cfg!(debug_assertions),
        };
        if full {
            Self {
                label: "full",
                threads: 12,
                buffer_ops: 600,
                trigger_ops: 2_000,
            }
        } else {
            Self {
                label: "ci",
                threads: 6,
                buffer_ops: 160,
                trigger_ops: 400,
            }
        }
    }
}

fn next_rand(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

#[test]
#[ignore = "stress test — run on CI via -- --ignored"]
fn concurrent_file_buffer_add_remove_toggle_and_query_storm() {
    let scale = Scale::from_env();
    let temp = tempfile::tempdir().expect("isolated tempdir");
    let target_dir = temp.path().join("target_out");
    let nested = temp.path().join("pool").join("sub");
    std::fs::create_dir_all(&target_dir).expect("target_out");
    std::fs::create_dir_all(&nested).expect("pool/sub");

    let pool: Arc<Vec<PathBuf>> = Arc::new(
        (0..96usize)
            .map(|idx| {
                let path = temp.path().join("pool").join(format!("item_{idx:03}.txt"));
                std::fs::write(&path, format!("payload-{idx}")).expect("write pool file");
                path
            })
            .collect(),
    );

    let buffer = Arc::new(FileBuffer::new());
    let barrier = Arc::new(Barrier::new(scale.threads));
    let start = Instant::now();

    std::thread::scope(|scope| {
        for worker in 0..scale.threads {
            let buffer = Arc::clone(&buffer);
            let pool = Arc::clone(&pool);
            let barrier = Arc::clone(&barrier);
            let target = target_dir.clone();
            let sub = nested.clone();
            scope.spawn(move || {
                let mut rng = 0xC0FF_EE00_u64 ^ (worker as u64 * 7_919);
                barrier.wait();
                for step in 0..scale.buffer_ops {
                    if worker == 0 && step == scale.buffer_ops / 2 {
                        std::fs::remove_file(&pool[0]).expect("delete pool[0] mid-storm");
                    }
                    let pick = (next_rand(&mut rng) as usize) % pool.len();
                    let candidate = if step.is_multiple_of(3) {
                        sub.join("..").join(format!("item_{pick:03}.txt"))
                    } else {
                        pool[pick].clone()
                    };
                    match step % 6 {
                        0 => {
                            let (BufferChange::Added(n)
                            | BufferChange::AlreadyPresent(n)
                            | BufferChange::Full(n)) = buffer.add(candidate);
                            assert!(n <= MAX_BUFFERED_FILES);
                        }
                        1 => {
                            let (BufferToggle::Added(n)
                            | BufferToggle::Removed(n)
                            | BufferToggle::Full(n)) = buffer.toggle(candidate);
                            assert!(n <= MAX_BUFFERED_FILES);
                        }
                        2 => {
                            let _ = buffer.remove(&candidate);
                        }
                        3 => {
                            let _ = buffer.contains(&candidate);
                            let snap = buffer.paths();
                            assert!(snap.len() <= MAX_BUFFERED_FILES);
                            let unique: HashSet<&PathBuf> = snap.iter().collect();
                            assert_eq!(unique.len(), snap.len(), "duplicate path in FileBuffer");
                        }
                        4 => {
                            let items = buffer.batch_items(Some(&target), worker.is_multiple_of(2));
                            if !items.is_empty() {
                                assert_eq!(
                                    items.len(),
                                    if worker.is_multiple_of(2) { 10 } else { 9 }
                                );
                            }
                        }
                        _ => {
                            let _ = buffer.prune_missing();
                        }
                    }
                }
            });
        }
    });

    let elapsed = start.elapsed();
    let total_ops = scale.threads * scale.buffer_ops;

    let _ = buffer.clear();
    let _ = buffer.add(pool[0].clone());
    assert_eq!(
        buffer.prune_missing(),
        1,
        "prune_missing must drop deleted pool[0]"
    );
    assert!(!buffer.contains(&pool[0]));

    let len_now = buffer.len();
    assert_eq!(
        buffer.add(PathBuf::new()),
        BufferChange::AlreadyPresent(len_now)
    );
    assert_eq!(buffer.toggle(PathBuf::new()), BufferToggle::Full(len_now));

    for path in pool.iter().skip(1) {
        let _ = buffer.add(path.clone());
    }
    assert_eq!(buffer.len(), MAX_BUFFERED_FILES);
    let overflow = temp.path().join("pool").join("overflow_extra.txt");
    std::fs::write(&overflow, "overflow").expect("write overflow");
    assert_eq!(
        buffer.add(overflow.clone()),
        BufferChange::Full(MAX_BUFFERED_FILES)
    );
    assert_eq!(
        buffer.toggle(overflow),
        BufferToggle::Full(MAX_BUFFERED_FILES)
    );
    assert_eq!(buffer.clear(), MAX_BUFFERED_FILES);
    assert!(buffer.is_empty());

    eprintln!(
        "[STRESS][spark-core::file_buffer] scale={} threads={} ops={} elapsed_ms={:.2} ops_per_sec={:.0}",
        scale.label,
        scale.threads,
        total_ops,
        elapsed.as_secs_f64() * 1_000.0,
        total_ops as f64 / elapsed.as_secs_f64().max(1e-9),
    );
}

struct DynamicTriggerProvider {
    cache: Mutex<Option<Arc<Vec<PluginTriggerMeta>>>>,
    enabled_mask: Mutex<u32>,
    rebuilds: AtomicUsize,
}

impl DynamicTriggerProvider {
    fn new() -> Self {
        Self {
            cache: Mutex::new(None),
            enabled_mask: Mutex::new(0x00FF),
            rebuilds: AtomicUsize::new(0),
        }
    }

    fn toggle(&self, bit: u32) {
        {
            let mut mask = self.enabled_mask.lock().expect("mask mutex poisoned");
            *mask ^= 1 << (bit % 12);
        }
        let mut slot = self.cache.lock().expect("cache mutex poisoned");
        *slot = None;
    }
}

impl AsyncPluginProvider for DynamicTriggerProvider {
    fn static_triggers(&self) -> Vec<PluginTriggerMeta> {
        (*self.cached_static_triggers()).clone()
    }

    fn cached_static_triggers(&self) -> Arc<Vec<PluginTriggerMeta>> {
        {
            let slot = self.cache.lock().expect("cache mutex poisoned");
            if let Some(hit) = slot.as_ref() {
                return Arc::clone(hit);
            }
        }
        let mask = *self.enabled_mask.lock().expect("mask mutex poisoned");
        self.rebuilds.fetch_add(1, Ordering::Relaxed);
        let metas: Vec<PluginTriggerMeta> = (0..12u32)
            .filter(|bit| (mask & (1 << bit)) != 0)
            .map(|bit| PluginTriggerMeta {
                plugin_id: format!("plug-{bit:02}"),
                name: format!("Plugin {bit:02}"),
                trigger: format!("p{bit:02}"),
                icon_key: "plugin".to_owned(),
                accent_hex: "#10B981".to_owned(),
                placeholder: "Query".to_owned(),
                debounce_ms: 0,
            })
            .collect();
        let built = Arc::new(metas);
        let mut slot = self.cache.lock().expect("cache mutex poisoned");
        if let Some(existing) = slot.as_ref() {
            return Arc::clone(existing);
        }
        *slot = Some(Arc::clone(&built));
        built
    }

    fn query<'a>(
        &'a self,
        _ctx: QueryContext,
        _cancel: CancellationToken,
    ) -> Pin<Box<dyn Future<Output = Vec<SearchItem>> + Send + 'a>> {
        Box::pin(async { Vec::new() })
    }

    fn execute<'a>(
        &'a self,
        _plugin_id: &'a str,
        _action_id: &'a str,
        _payload: &'a str,
        _cancel: CancellationToken,
    ) -> Pin<Box<dyn Future<Output = anyhow::Result<PluginActionOutcome>> + Send + 'a>> {
        Box::pin(async { Err(anyhow::anyhow!("unused")) })
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "stress test — run on CI via -- --ignored"]
async fn concurrent_cached_static_triggers_and_parse_query_storm() {
    let scale = Scale::from_env();
    let provider = Arc::new(DynamicTriggerProvider::new());
    let clipboard = Arc::new(ClipboardStore::open_in_memory().expect("in-memory clipboard"));
    let engine = Arc::new(SparkEngine::with_apps(
        AppIndex::from_entries(Vec::new()),
        clipboard,
        Arc::clone(&provider) as Arc<dyn AsyncPluginProvider>,
    ));

    let first = engine.cached_plugin_triggers();
    let second = engine.cached_plugin_triggers();
    assert!(
        Arc::ptr_eq(&first, &second),
        "unmutated trigger cache must share Arc"
    );

    let barrier = Arc::new(Barrier::new(scale.threads));
    let start = Instant::now();
    std::thread::scope(|scope| {
        for worker in 0..scale.threads {
            let engine = Arc::clone(&engine);
            let provider = Arc::clone(&provider);
            let barrier = Arc::clone(&barrier);
            scope.spawn(move || {
                barrier.wait();
                for step in 0..scale.trigger_ops {
                    if worker == 0 && step.is_multiple_of(25) {
                        provider.toggle(step as u32);
                    } else {
                        let snap = engine.cached_plugin_triggers();
                        assert!(snap.len() <= 12);
                        let raw = format!("p{:02} payload", step % 12);
                        let (ctx, badge) = engine.parse_query(&raw, step as u64, 10);
                        if let Some(badge) = badge {
                            assert_eq!(badge.kind, TriggerKind::Plugin);
                            assert_eq!(ctx.trigger.as_deref(), Some(badge.keyword.as_str()));
                            assert_eq!(ctx.terms, "payload");
                        } else {
                            assert!(ctx.trigger.is_none());
                            assert_eq!(ctx.terms, raw);
                        }
                    }
                }
            });
        }
    });
    let elapsed = start.elapsed();
    let total_ops = scale.threads * scale.trigger_ops;
    eprintln!(
        "[STRESS][spark-core::triggers] scale={} threads={} ops={} rebuilds={} elapsed_ms={:.2} ops_per_sec={:.0}",
        scale.label,
        scale.threads,
        total_ops,
        provider.rebuilds.load(Ordering::Relaxed),
        elapsed.as_secs_f64() * 1_000.0,
        total_ops as f64 / elapsed.as_secs_f64().max(1e-9),
    );
    engine.close().await;
}
