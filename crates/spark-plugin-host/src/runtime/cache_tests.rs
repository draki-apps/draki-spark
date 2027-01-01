use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use super::WasmPluginHost;

fn github_wasm() -> PathBuf {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let candidates = [
        manifest_dir.join("../../plugins/target/wasm32-wasip2/release/spark_plugin_github.wasm"),
        manifest_dir.join(
            "../../plugins/spark-plugin-github/target/wasm32-wasip2/release/spark_plugin_github.wasm",
        ),
    ];
    candidates
        .into_iter()
        .find(|path| path.is_file())
        .expect("github wasm missing; run `just build-wasm`")
}

fn fresh_host() -> (tempfile::TempDir, WasmPluginHost) {
    let root = tempfile::tempdir().unwrap();
    let host = WasmPluginHost::new(
        Vec::new(),
        root.path().join("cache"),
        root.path().join("data"),
    )
    .unwrap();
    (root, host)
}

#[tokio::test]
async fn instance_pre_compiles_each_wasm_once() {
    let wasm = github_wasm();
    let (_root, host) = fresh_host();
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

/// Typing supersedes the running search on every keystroke. A query that is aborted while
/// its plugin is still compiling must not take the compile down with it, or the next
/// keystroke starts a second compile of the same component.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn aborted_first_load_keeps_compiling_and_is_reused() {
    let wasm = github_wasm();
    let (_root, host) = fresh_host();
    let inner = Arc::clone(&host.inner);
    let path = wasm.clone();
    let superseded = tokio::spawn(async move { inner.load_compiled(&path).await });
    tokio::time::timeout(Duration::from_secs(10), async {
        while host.inner.compile_count() == 0 {
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
    })
    .await
    .expect("first load never started compiling");
    superseded.abort();
    let aborted = superseded
        .await
        .err()
        .expect("the superseded load must be cancelled before the compile finishes");
    assert!(aborted.is_cancelled());

    host.inner.load_compiled(&wasm).await.unwrap();
    host.inner.load_compiled(&wasm).await.unwrap();
    assert_eq!(host.inner.compile_count(), 1);
}
