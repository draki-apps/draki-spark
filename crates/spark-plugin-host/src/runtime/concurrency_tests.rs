use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use spark_core::{AsyncClose, AsyncPluginProvider, QueryContext};
use tokio_util::sync::CancellationToken;

use crate::manifest::{GlobalMatchManifest, MatchEnv, PluginManifest};
use crate::runtime::store::open_store;
use crate::runtime::{EPOCH_INTERVAL, MAX_CONCURRENT_WASM_CALLS, WasmPluginHost};

fn plugins_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../plugins")
}

fn query_ctx(trigger: Option<&str>, terms: &str) -> QueryContext {
    QueryContext {
        generation: 1,
        raw_query: match trigger {
            Some(t) if terms.is_empty() => t.to_string(),
            Some(t) => format!("{t} {terms}"),
            None => terms.to_string(),
        },
        trigger: trigger.map(str::to_string),
        terms: terms.to_string(),
        limit: 20,
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn epoch_ticker_stays_parked_when_idle_and_wakes_only_with_active_stores() {
    let root = tempfile::tempdir().expect("tempdir");
    let plugin_dir = root.path().join("demo");
    fs::create_dir_all(&plugin_dir).expect("plugin dir");
    fs::write(
        plugin_dir.join("spark-plugin.toml"),
        "id = \"demo\"\nname = \"Demo\"\nversion = \"0.1.0\"\ndescription = \"d\"\n\
         entry = \"demo.wasm\"\ntrigger = \"dm\"\nicon_key = \"plugin\"\n\
         accent_hex = \"#111111\"\nplaceholder = \"d\"\n",
    )
    .expect("manifest");

    let host = WasmPluginHost::new(
        vec![plugin_dir],
        root.path().join("cache"),
        root.path().join("data"),
    )
    .expect("host");

    // Zero active stores -> epoch ticker must sleep with zero periodic ticks.
    assert_eq!(host.inner.active_store_count(), 0);
    let baseline = host.inner.epoch_tick_count();
    tokio::time::sleep(EPOCH_INTERVAL * 3).await;
    assert_eq!(
        host.inner.epoch_tick_count(),
        baseline,
        "idle host must not hot-spin epoch ticker"
    );

    // Opening a store acquires an EpochLease and wakes the ticker.
    let entry = host.find_plugin("demo").expect("demo entry");
    {
        let _store = open_store(&host.inner, &entry, &CancellationToken::new());
        assert_eq!(host.inner.active_store_count(), 1);
        tokio::time::timeout(Duration::from_secs(1), async {
            while host.inner.epoch_tick_count() == baseline {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .expect("active store must wake epoch ticker");
    }

    // Dropping the last store parks the ticker immediately.
    assert_eq!(host.inner.active_store_count(), 0);
    tokio::time::sleep(Duration::from_millis(10)).await;
    let parked_ticks = host.inner.epoch_tick_count();
    tokio::time::sleep(EPOCH_INTERVAL * 3).await;
    assert_eq!(
        host.inner.epoch_tick_count(),
        parked_ticks,
        "dropping last store must park epoch ticker without further ticks"
    );
    host.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn concurrent_invoke_query_never_holds_host_mutexes_and_releases_slots_on_cancel() {
    let root = tempfile::tempdir().expect("tempdir");
    let host = Arc::new(
        WasmPluginHost::new(
            vec![plugins_root()],
            root.path().join("cache"),
            root.path().join("data"),
        )
        .expect("wasm host"),
    );

    // Hold all WASM execution permits artificially to simulate 16 stalled in-flight guests.
    let held_permits = host
        .inner
        .wasm_permits
        .acquire_many(MAX_CONCURRENT_WASM_CALLS as u32)
        .await
        .expect("acquire permits");

    // Queue a superseded generation waiting for WASM slots; host metadata & KV APIs must stay
    // 100% lock-free and responsive while WASM queries are queued/in-flight!
    let stale_cancel = CancellationToken::new();
    let stale_host = Arc::clone(&host);
    let stale_token = stale_cancel.clone();
    let stale_task = tokio::spawn(async move {
        stale_host
            .query(query_ctx(Some("gpt"), "ownership"), stale_token)
            .await
    });
    tokio::task::yield_now().await;

    let meta_start = Instant::now();
    assert!(host.is_enabled("ai"));
    let triggers = host.cached_static_triggers();
    assert!(!triggers.is_empty());
    host.set_plugin_kv("ai", "probe", "nonblocking")
        .expect("kv write while query in flight");
    assert_eq!(
        host.inner.kv_get("ai", "probe").as_deref(),
        Some("nonblocking")
    );
    assert!(
        meta_start.elapsed() < Duration::from_millis(100),
        "host mutexes blocked behind queued WASM query"
    );

    // Superseding the keystroke cancels the waiting query immediately without touching permits.
    stale_cancel.cancel();
    let stale_items = tokio::time::timeout(Duration::from_millis(200), stale_task)
        .await
        .expect("superseded query must abort promptly")
        .expect("join stale task");
    assert!(stale_items.is_empty());

    // Release slots and run 4 distinct WASM plugins concurrently without mutual blocking.
    drop(held_permits);
    let (h1, h2, h3, h4) = (
        Arc::clone(&host),
        Arc::clone(&host),
        Arc::clone(&host),
        Arc::clone(&host),
    );
    let (ai, emoji, dev, case) = tokio::join!(
        h1.query(
            query_ctx(Some("gpt"), "borrow checker"),
            CancellationToken::new()
        ),
        h2.query(query_ctx(Some("em"), "rocket"), CancellationToken::new()),
        h3.query(
            query_ctx(Some("dev"), "b64 spark"),
            CancellationToken::new()
        ),
        h4.query(
            query_ctx(Some("case"), "hello world"),
            CancellationToken::new()
        ),
    );
    assert!(!ai.is_empty(), "ai query empty");
    assert!(!emoji.is_empty(), "emoji query empty");
    assert!(!dev.is_empty(), "devtools query empty");
    assert!(!case.is_empty(), "case-converter query empty");
    assert_eq!(host.inner.active_store_count(), 0);
    assert_eq!(
        host.inner.wasm_permits.available_permits(),
        MAX_CONCURRENT_WASM_CALLS
    );

    host.close().await;
}

#[test]
fn recovers_cleanly_from_poisoned_mutexes_without_panicking() {
    let root = tempfile::tempdir().expect("tempdir");
    let plugin_dir = root.path().join("notes");
    fs::create_dir_all(&plugin_dir).expect("dir");
    fs::write(
        plugin_dir.join("spark-plugin.toml"),
        "id = \"notes\"\nname = \"Notes\"\nversion = \"0.1.0\"\ndescription = \"n\"\n\
         entry = \"notes.wasm\"\ntrigger = \"nt\"\naliases = [\"note\"]\n\
         icon_key = \"note\"\naccent_hex = \"#222222\"\nplaceholder = \"n\"\n",
    )
    .expect("manifest");

    let host = Arc::new(
        WasmPluginHost::new(
            vec![plugin_dir],
            root.path().join("cache"),
            root.path().join("data"),
        )
        .expect("host"),
    );

    let poison_host = Arc::clone(&host);
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
        let _g1 = poison_host.inner.user_overrides.lock().unwrap();
        let _g2 = poison_host.inner.triggers_cache.lock().unwrap();
        let _g3 = poison_host.inner.active_context.lock().unwrap();
        let _g4 = poison_host.inner.kv.lock().unwrap();
        panic!("simulate thread panic while holding locks");
    }));

    assert!(host.inner.user_overrides.is_poisoned());
    assert!(host.is_enabled("notes"));
    host.set_enabled("notes", false);
    assert!(!host.is_enabled("notes"));
    host.clear_override("notes");
    assert_eq!(host.cached_static_triggers().len(), 2);
    assert_eq!(
        host.matching(&query_ctx(Some("NOTE"), "hello")).len(),
        1,
        "alias matching must recover after poison"
    );
    host.set_plugin_kv("notes", "k", "v")
        .expect("kv_set recovers from poisoned map");
    assert_eq!(host.inner.kv_get("notes", "k").as_deref(), Some("v"));
}

#[test]
fn hot_path_matching_and_manifest_validation_reject_edge_cases() {
    let root = tempfile::tempdir().expect("tempdir");
    let p1 = root.path().join("p1");
    fs::create_dir_all(&p1).expect("dir");
    fs::write(
        p1.join("spark-plugin.toml"),
        "id = \"alpha\"\nname = \"Alpha\"\nversion = \"0.1.0\"\ndescription = \"a\"\n\
         entry = \"alpha.wasm\"\ntrigger = \"al\"\naliases = [\"alp\", \"AL\"]\nglobal = true\n\
         icon_key = \"plugin\"\naccent_hex = \"#123456\"\nplaceholder = \"a\"\n\n\
         [global_match]\nprefixes = [\"   \", \"otpauth://\"]\nexact_keywords = [\"  \", \"totp\"]\n",
    )
    .expect("manifest");
    let host = WasmPluginHost::new(
        vec![p1],
        root.path().join("cache"),
        root.path().join("data"),
    )
    .expect("host");

    // Empty global terms and whitespace-only explicit triggers short-circuit with zero matches.
    assert!(host.matching(&query_ctx(None, "")).is_empty());
    assert!(host.matching(&query_ctx(None, "   \t\n ")).is_empty());
    assert!(host.matching(&query_ctx(Some("   "), "term")).is_empty());

    // Whitespace-only prefix/exact_keyword entries must NEVER wildcard-match unrelated terms!
    assert!(host.matching(&query_ctx(None, "safari")).is_empty());
    assert_eq!(host.matching(&query_ctx(None, "otpauth://totp/x")).len(), 1);
    assert_eq!(host.matching(&query_ctx(None, "  TOTP ")).len(), 1);

    // Trigger, id, and deduplicated aliases match case-insensitively.
    for trig in ["al", "AL", " alp ", "ALPHA"] {
        assert_eq!(host.matching(&query_ctx(Some(trig), "")).len(), 1, "{trig}");
    }
    assert_eq!(host.cached_static_triggers().len(), 2);

    // Direct GlobalMatchManifest check for whitespace-only prefix parity.
    let gm = GlobalMatchManifest {
        prefixes: vec!["   ".into()],
        ..GlobalMatchManifest::default()
    };
    assert!(!gm.matches("anything", &MatchEnv::default()));

    // Manifest validation enforces identifier, path traversal, domain, debounce, and memory bounds.
    let valid_base = "id = \"ok\"\nname = \"Ok\"\nversion = \"0.1.0\"\ndescription = \"d\"\n\
                      entry = \"ok.wasm\"\ntrigger = \"ok\"\nicon_key = \"p\"\n\
                      accent_hex = \"#000\"\nplaceholder = \"p\"\n";
    let base: PluginManifest = toml::from_str(valid_base).expect("parse base");
    base.validate().expect("base valid");

    let mut bad_id = base.clone();
    bad_id.id = "...".to_string();
    assert!(bad_id.validate().is_err());

    let mut bad_entry = base.clone();
    bad_entry.entry = "../escape.wasm".to_string();
    assert!(bad_entry.validate().is_err());

    let mut bad_debounce = base.clone();
    bad_debounce.debounce_ms = 60_000;
    assert!(bad_debounce.validate().is_err());

    let mut bad_domain = base.clone();
    bad_domain.permissions.allowed_domains = vec!["https://api.github.com/v1".to_string()];
    assert!(bad_domain.validate().is_err());

    let mut bad_mem = base;
    bad_mem.permissions.max_memory_mb = 4_096;
    assert!(bad_mem.validate().is_err());
}
