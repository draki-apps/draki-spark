use std::fs;
use std::sync::{Arc, Barrier};

use crate::runtime::WasmPluginHost;

use super::{
    MAX_KV_KEY_BYTES, MAX_KV_KEYS_PER_PLUGIN, MAX_KV_TOTAL_BYTES_PER_PLUGIN, MAX_KV_VALUE_BYTES,
    sanitize_id,
};

fn fresh_host() -> (tempfile::TempDir, WasmPluginHost) {
    let root = tempfile::tempdir().expect("tempdir");
    let host = WasmPluginHost::new(
        Vec::new(),
        root.path().join("cache"),
        root.path().join("data"),
    )
    .expect("create host");
    (root, host)
}

#[test]
fn enforces_key_value_count_and_total_byte_bounds() {
    let (root, host) = fresh_host();
    let inner = &host.inner;

    // Empty, NUL, and oversized keys are rejected on set and return None on get.
    assert!(inner.kv_set("demo", "", "v").is_err());
    assert!(inner.kv_set("demo", "bad\0key", "v").is_err());
    let huge_key = "k".repeat(MAX_KV_KEY_BYTES + 1);
    assert!(inner.kv_set("demo", &huge_key, "v").is_err());
    assert_eq!(inner.kv_get("demo", ""), None);
    assert_eq!(inner.kv_get("demo", "bad\0key"), None);
    assert_eq!(inner.kv_get("demo", &huge_key), None);

    // Oversized values are rejected; exact-limit values succeed.
    let too_big_val = "v".repeat(MAX_KV_VALUE_BYTES + 1);
    assert!(inner.kv_set("demo", "k1", &too_big_val).is_err());
    let max_val = "v".repeat(MAX_KV_VALUE_BYTES);
    inner.kv_set("demo", "k1", &max_val).expect("max value ok");
    assert_eq!(
        inner.kv_get("demo", "k1").as_deref(),
        Some(max_val.as_str())
    );

    // Fill up toward MAX_KV_TOTAL_BYTES_PER_PLUGIN and verify over-budget write leaves state intact.
    assert_eq!(MAX_KV_TOTAL_BYTES_PER_PLUGIN, 512 * 1024);
    for idx in 2..=8 {
        let key = format!("chunk-{idx}");
        inner
            .kv_set("budget", &key, &max_val)
            .expect("within 512 KiB budget");
    }
    // 7 * 64 KiB = 448 KiB; adding two more 64 KiB entries must exceed 512 KiB.
    let _ = inner.kv_set("budget", "chunk-9", &"x".repeat(60_000));
    let overflow = inner.kv_set("budget", "chunk-10", &max_val);
    assert!(overflow.is_err(), "expected total byte cap error");
    assert_eq!(inner.kv_get("budget", "chunk-10"), None);

    // Enforce MAX_KV_KEYS_PER_PLUGIN (256), while still permitting updates to existing keys.
    for idx in 0..MAX_KV_KEYS_PER_PLUGIN {
        let key = format!("key-{idx:03}");
        inner.kv_set("many", &key, "1").expect("insert within cap");
    }
    let extra = inner.kv_set("many", "key-overflow", "1");
    assert!(extra.is_err(), "257th distinct key must fail");
    assert_eq!(inner.kv_get("many", "key-overflow"), None);

    inner
        .kv_set("many", "key-000", "updated")
        .expect("updating existing key at max count must succeed");
    assert_eq!(inner.kv_get("many", "key-000").as_deref(), Some("updated"));

    // Verify no leftover `.tmp.` files exist after successful and rejected writes.
    let plugin_data = root.path().join("data").join("many");
    let leftovers: Vec<_> = fs::read_dir(&plugin_data)
        .expect("read data dir")
        .filter_map(Result::ok)
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| name != "kv.json")
        .collect();
    assert!(
        leftovers.is_empty(),
        "unexpected temp leftovers: {leftovers:?}"
    );
}

#[test]
fn atomic_persistence_survives_reload_sanitizes_ids_and_recovers_corrupt_files() {
    let (root, host) = fresh_host();
    let cache_dir = root.path().join("cache");
    let data_dir = root.path().join("data");

    host.set_plugin_kv("github", "token", "ghp_atomic_123")
        .expect("persist kv");
    assert!(host.inner.kv_is_cached("github"));

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let file_mode = fs::metadata(data_dir.join("github/kv.json"))
            .expect("kv metadata")
            .permissions()
            .mode()
            & 0o777;
        let dir_mode = fs::metadata(data_dir.join("github"))
            .expect("dir metadata")
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(file_mode, 0o600);
        assert_eq!(dir_mode, 0o700);
    }

    // Reloading in a fresh host reads persisted state lazily from disk.
    let reloaded =
        WasmPluginHost::new(Vec::new(), cache_dir.clone(), data_dir.clone()).expect("reload host");
    assert!(!reloaded.inner.kv_is_cached("github"));
    assert_eq!(
        reloaded.inner.kv_get("github", "token").as_deref(),
        Some("ghp_atomic_123")
    );
    assert!(reloaded.inner.kv_is_cached("github"));

    // Path-traversal or dot-only plugin IDs stay confined under data_dir.
    assert_eq!(sanitize_id(""), "plugin");
    assert_eq!(sanitize_id("."), "plugin");
    assert_eq!(sanitize_id(".."), "plugin");
    assert_eq!(sanitize_id("..."), "plugin");
    let sanitized = sanitize_id("../evil/escape");
    assert!(!sanitized.contains('/') && !sanitized.contains('\\'));
    reloaded
        .inner
        .kv_set("../evil/escape", "safe", "confined")
        .expect("confined write");
    assert!(data_dir.join(&sanitized).join("kv.json").is_file());

    // Corrupt JSON on disk degrades cleanly to an empty map instead of panicking.
    let corrupt_dir = data_dir.join("corrupt");
    fs::create_dir_all(&corrupt_dir).expect("corrupt dir");
    fs::write(corrupt_dir.join("kv.json"), b"{not valid json").expect("write corrupt");
    let third = WasmPluginHost::new(Vec::new(), cache_dir, data_dir).expect("third host");
    assert_eq!(third.inner.kv_get("corrupt", "anything"), None);
    third
        .inner
        .kv_set("corrupt", "healed", "yes")
        .expect("overwrite corrupt kv");
    assert_eq!(
        third.inner.kv_get("corrupt", "healed").as_deref(),
        Some("yes")
    );
}

#[cfg(unix)]
#[test]
fn rejects_symlinked_kv_file_and_directory() {
    use std::os::unix::fs::symlink;

    let (root, host) = fresh_host();
    let outside = root.path().join("outside_secret.json");
    fs::write(&outside, r#"{"leaked":"secret"}"#).expect("write outside");

    let sym_plugin_dir = root.path().join("data").join("sym-file");
    fs::create_dir_all(&sym_plugin_dir).expect("sym plugin dir");
    symlink(&outside, sym_plugin_dir.join("kv.json")).expect("create file symlink");

    // Reads ignore symlinked kv.json; writes refuse to clobber or follow it.
    assert_eq!(host.inner.kv_get("sym-file", "leaked"), None);
    let err = host
        .inner
        .kv_set("sym-file", "k", "overwrite")
        .expect_err("symlink target must fail");
    assert!(err.contains("symlink"), "got: {err}");
    assert_eq!(
        fs::read_to_string(&outside).expect("outside intact"),
        r#"{"leaked":"secret"}"#
    );
}

#[test]
fn concurrent_multi_plugin_kv_writes_and_reads_remain_consistent() {
    let (root, host) = fresh_host();
    let host = Arc::new(host);
    let workers = 6usize;
    let barrier = Arc::new(Barrier::new(workers));

    std::thread::scope(|scope| {
        for worker in 0..workers {
            let host = Arc::clone(&host);
            let barrier = Arc::clone(&barrier);
            scope.spawn(move || {
                let plugin = if worker % 2 == 0 {
                    "shared-a"
                } else {
                    "shared-b"
                };
                barrier.wait();
                for step in 0..20 {
                    let key = format!("w{worker}-s{step}");
                    let val = format!("val-{worker}-{step}");
                    host.inner
                        .kv_set(plugin, &key, &val)
                        .expect("concurrent kv_set");
                    assert_eq!(
                        host.inner.kv_get(plugin, &key).as_deref(),
                        Some(val.as_str())
                    );
                }
            });
        }
    });

    for plugin in ["shared-a", "shared-b"] {
        let raw = fs::read_to_string(root.path().join("data").join(plugin).join("kv.json"))
            .expect("read final kv.json");
        let parsed: std::collections::BTreeMap<String, String> =
            serde_json::from_str(&raw).expect("final kv.json must be valid JSON");
        assert_eq!(parsed.len(), 3 * 20);
    }
}
