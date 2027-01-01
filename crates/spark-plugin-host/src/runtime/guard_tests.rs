use std::path::PathBuf;
use std::sync::Arc;

use tokio_util::sync::CancellationToken;

use super::WasmPluginHost;
use super::draki::spark_plugin::types::ExecRequest;
use super::store::open_store;

const SCOPED: &str = r##"
id = "scoped"
name = "Scoped"
version = "0.2.0"
description = "cwd and read guards"
entry = "scoped.wasm"
trigger = "scoped"
icon_key = "plugin"
accent_hex = "#111111"
placeholder = "scoped"

[permissions]
capabilities = ["exec", "fs:read", "fs:write", "preview:read", "media:ocr"]
allowed_commands = ["true"]
allowed_paths = ["__ROOT__", "$CACHE"]
max_memory_mb = 32
"##;

fn host_with(manifest: &str) -> (tempfile::TempDir, WasmPluginHost) {
    let root = tempfile::tempdir().unwrap();
    let plugin = root.path().join("scoped");
    std::fs::create_dir_all(&plugin).unwrap();
    let body = manifest.replace("__ROOT__", &root.path().display().to_string());
    std::fs::write(plugin.join("spark-plugin.toml"), body).unwrap();
    let host = WasmPluginHost::new(
        vec![plugin],
        root.path().join("cache"),
        root.path().join("data"),
    )
    .unwrap();
    (root, host)
}

fn exec(cwd: Option<&str>) -> ExecRequest {
    ExecRequest {
        program: "true".to_string(),
        args: Vec::new(),
        cwd: cwd.map(str::to_string),
        env: Vec::new(),
        stdin: None,
        timeout_ms: Some(500),
    }
}

#[tokio::test]
async fn out_of_scope_cwd_is_rejected() {
    let (root, host) = host_with(SCOPED);
    let outside = tempfile::tempdir().unwrap();
    let entry = host.find_plugin("scoped").unwrap();
    let mut store = open_store(&host.inner, &entry, &CancellationToken::new());
    let err = store
        .data_mut()
        .run_command(exec(Some(&outside.path().display().to_string())))
        .await
        .unwrap_err();
    assert!(
        err.contains("outside the allowed scope"),
        "expected scope error, got {err}"
    );
    let inside = store
        .data_mut()
        .run_command(exec(Some(&root.path().display().to_string())))
        .await;
    let message = inside
        .as_ref()
        .err()
        .map(|err| err.to_string())
        .unwrap_or_default();
    assert!(
        inside.is_ok() || !message.contains("outside the allowed scope"),
        "in-scope cwd was treated as out of scope: {message}"
    );
}

#[tokio::test]
async fn delegated_reads_are_attenuated_and_writes_stay_forbidden() {
    let (root, host) = host_with(SCOPED);
    let exact = root.path().join("note.txt");
    let sibling = root.path().join("other.txt");
    std::fs::write(&exact, b"secret").unwrap();
    std::fs::write(&sibling, b"nope").unwrap();
    let cache_file = root.path().join("cache").join("thumb.bin");
    std::fs::write(&cache_file, b"cached").unwrap();
    let entry = host.find_plugin("scoped").unwrap();
    let mut store = open_store(&host.inner, &entry, &CancellationToken::new());
    store.data_mut().call_ctx.depth = 1;
    store.data_mut().call_ctx.delegated_read_path = Some(exact.clone());
    assert_eq!(
        store
            .data()
            .read_bytes(&exact.display().to_string())
            .unwrap(),
        b"secret"
    );
    let denied = store
        .data()
        .read_bytes(&sibling.display().to_string())
        .unwrap_err();
    assert!(
        denied.contains("outside the allowed scope"),
        "sibling read should fail, got {denied}"
    );
    assert_eq!(
        store
            .data()
            .read_bytes(&cache_file.display().to_string())
            .unwrap(),
        b"cached"
    );
    let write = store
        .data()
        .write_bytes(&exact.display().to_string(), b"overwrite", false)
        .unwrap_err();
    assert!(
        write.contains("delegated file"),
        "delegated write should fail, got {write}"
    );
    store
        .data()
        .write_bytes(&cache_file.display().to_string(), b"ok", false)
        .unwrap();
}

#[tokio::test]
async fn cross_plugin_recursion_stops_before_dispatch() {
    let (_root, host) = host_with(SCOPED);
    let entry = host.find_plugin("scoped").unwrap();
    let mut store = open_store(&host.inner, &entry, &CancellationToken::new());
    store.data_mut().call_ctx.depth = 1;
    let err = store
        .data_mut()
        .preview_path("/tmp/missing", 0)
        .await
        .unwrap_err();
    assert_eq!(err, "cross-plugin recursion limit");
    let err = store
        .data_mut()
        .recognize_image("/tmp/missing")
        .await
        .unwrap_err();
    assert_eq!(err, "cross-plugin recursion limit");
}

#[tokio::test]
async fn preview_registry_arc_is_cached_until_enablement_changes() {
    let (_root, host) = host_with(SCOPED);
    let first = host.preview_registry();
    let second = host.preview_registry();
    assert!(Arc::ptr_eq(&first, &second));
    let ocr = host.ocr_registry();
    assert!(Arc::ptr_eq(&ocr, &host.ocr_registry()));
    host.set_enabled("scoped", false);
    assert!(!Arc::ptr_eq(&first, &host.preview_registry()));
    assert!(!Arc::ptr_eq(&ocr, &host.ocr_registry()));
    host.clear_override("scoped");
    let _ = host.build_preview_registry();
    let _ = host.build_ocr_registry();
}

#[tokio::test]
async fn instance_pre_compiles_each_wasm_once() {
    let wasm = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../plugins/target/wasm32-wasip2/release/spark_plugin_github.wasm");
    if !wasm.is_file() {
        let alt = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(
            "../../plugins/spark-plugin-github/target/wasm32-wasip2/release/spark_plugin_github.wasm",
        );
        assert!(alt.is_file() || wasm.is_file(), "github wasm missing");
    }
    let wasm = if wasm.is_file() {
        wasm
    } else {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(
            "../../plugins/spark-plugin-github/target/wasm32-wasip2/release/spark_plugin_github.wasm",
        )
    };
    let root = tempfile::tempdir().unwrap();
    let host = WasmPluginHost::new(
        Vec::new(),
        root.path().join("cache"),
        root.path().join("data"),
    )
    .unwrap();
    let first = host.inner.load_compiled(&wasm).await.unwrap();
    let second = host.inner.load_compiled(&wasm).await.unwrap();
    assert_eq!(host.inner.compile_count(), 1);
    let left = Arc::clone(&host.inner);
    let right = Arc::clone(&host.inner);
    let wasm_a = wasm.clone();
    let wasm_b = wasm.clone();
    let (a, b) = tokio::join!(left.load_compiled(&wasm_a), right.load_compiled(&wasm_b));
    a.unwrap();
    b.unwrap();
    assert_eq!(host.inner.compile_count(), 1);
    let _ = (first.component.clone(), second.pre.engine().clone());
}
