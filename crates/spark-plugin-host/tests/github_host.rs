//! Loads the real GitHub component and checks async query, execute, cancellation, and SSRF policy.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use spark_core::{AsyncClose, AsyncPluginProvider, ItemAction, QueryContext};
use spark_plugin_host::{PermissionError, PermissionGuard, WasmPluginHost};
use tokio_util::sync::CancellationToken;

fn release_wasm() -> PathBuf {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let manifest_dir = manifest_dir.canonicalize().unwrap_or(manifest_dir);
    let workspace =
        manifest_dir.join("../../plugins/target/wasm32-wasip2/release/spark_plugin_github.wasm");
    if workspace.is_file() {
        return workspace;
    }
    manifest_dir.join(
        "../../plugins/spark-plugin-github/target/wasm32-wasip2/release/spark_plugin_github.wasm",
    )
}

fn write_manifest(dir: &std::path::Path, id: &str, trigger: &str, entry: &str) {
    let toml = format!(
        r##"id = "{id}"
name = "GitHub"
version = "0.1.0"
description = "Search GitHub repositories, issues, and pull requests"
entry = "{entry}"
trigger = "{trigger}"
global = true
icon_key = "github"
accent_hex = "#24292F"
placeholder = "Search GitHub repos or type issue:<query>..."
debounce_ms = 180

[permissions]
allowed_domains = ["api.github.com"]
max_memory_mb = 64
"##
    );
    std::fs::write(dir.join("spark-plugin.toml"), toml).unwrap();
}

fn query(trigger: Option<&str>, terms: &str) -> QueryContext {
    QueryContext {
        generation: 1,
        raw_query: match trigger {
            Some(trigger) => format!("{trigger} {terms}"),
            None => terms.to_string(),
        },
        trigger: trigger.map(str::to_string),
        terms: terms.to_string(),
        limit: 20,
    }
}

fn titles(items: &[spark_core::SearchItem]) -> Vec<&str> {
    items.iter().map(|item| item.title.as_str()).collect()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn github_component_queries_executes_and_cancels() {
    let wasm = release_wasm();
    assert!(
        wasm.is_file(),
        "build the GitHub plugin first: missing {}",
        wasm.display()
    );
    let root = tempfile::tempdir().unwrap();
    let plugin_dir = root.path().join("github");
    let alt_dir = root.path().join("github-alt");
    std::fs::create_dir_all(&plugin_dir).unwrap();
    std::fs::create_dir_all(&alt_dir).unwrap();
    std::fs::copy(&wasm, plugin_dir.join("spark_plugin_github.wasm")).unwrap();
    write_manifest(&plugin_dir, "github", "gh", "spark_plugin_github.wasm");
    std::fs::copy(&wasm, alt_dir.join("spark_plugin_github.wasm")).unwrap();
    write_manifest(&alt_dir, "github-alt", "gh2", "spark_plugin_github.wasm");

    let host = WasmPluginHost::new(
        vec![plugin_dir.clone()],
        root.path().join("cache"),
        root.path().join("data"),
    )
    .unwrap();
    let triggers = host.static_triggers();
    assert_eq!(triggers.len(), 1);
    assert_eq!(triggers[0].plugin_id, "github");
    assert_eq!(triggers[0].trigger, "gh");
    assert_eq!(triggers[0].debounce_ms, 180);

    let manifest = host
        .loaded_manifests()
        .into_iter()
        .find(|item| item.id == "github")
        .unwrap();
    let guard = PermissionGuard::new(manifest.permissions.allowed_domains.clone());
    assert!(
        guard
            .check_http_url("https://api.github.com/search/repositories?q=rust")
            .is_ok()
    );
    assert!(matches!(
        guard.check_http_url("https://127.0.0.1/"),
        Err(PermissionError::SsrfBlocked { .. })
    ));
    assert!(guard.check_http_url("https://169.254.169.254/").is_err());
    assert!(matches!(
        guard.check_http_url("file:///etc/passwd"),
        Err(PermissionError::SchemeDenied { .. })
    ));
    assert!(guard.check_http_url("http://api.github.com/").is_err());

    let quick = host
        .query(query(Some("gh"), "z"), CancellationToken::new())
        .await;
    let quick_titles = titles(&quick);
    assert!(
        quick_titles.contains(&"Open GitHub"),
        "titles: {quick_titles:?}"
    );
    assert!(
        quick_titles
            .iter()
            .any(|title| title.contains("Search GitHub for 'z'"))
    );
    assert!(
        quick_titles
            .iter()
            .any(|title| title.contains("Search GitHub Issues for 'z'"))
    );
    assert!(
        quick
            .iter()
            .all(|item| item.kind == spark_core::ItemKind::Plugin)
    );

    let ignored = host
        .query(query(Some("nope"), "tokio"), CancellationToken::new())
        .await;
    assert!(ignored.is_empty());

    let jumped = host
        .query(
            query(Some("gh"), "rust-lang/rust"),
            CancellationToken::new(),
        )
        .await;
    let jump = jumped
        .iter()
        .find(|item| item.title == "rust-lang/rust")
        .unwrap_or_else(|| panic!("missing repo jump in {:?}", titles(&jumped)));
    match &jump.primary_action {
        ItemAction::OpenUrl { url } => {
            assert_eq!(url, "https://github.com/rust-lang/rust");
        }
        other => panic!("unexpected action {other:?}"),
    }
    assert!(jump
        .secondary_actions
        .iter()
        .any(|action| matches!(&action.action, ItemAction::CopyText { text } if text.contains("git clone"))));

    host.set_plugin_kv("github", "github_token", "ghp_test")
        .unwrap();
    let kv = std::fs::read_to_string(root.path().join("data/github/kv.json")).unwrap();
    assert!(kv.contains("ghp_test"));
    let authed = host
        .query(query(Some("GH"), "ab"), CancellationToken::new())
        .await;
    assert!(titles(&authed).contains(&"Open GitHub"));

    let copied = host
        .execute(
            "github",
            "copy-clone",
            "git clone https://github.com/rust-lang/rust.git",
            CancellationToken::new(),
        )
        .await
        .unwrap();
    assert_eq!(
        copied.copy_text.as_deref(),
        Some("git clone https://github.com/rust-lang/rust.git")
    );
    assert!(!copied.close_launcher);
    let opened = host
        .execute(
            "github",
            "open-github",
            "https://github.com/rust-lang/rust",
            CancellationToken::new(),
        )
        .await
        .unwrap();
    assert_eq!(
        opened.open_url.as_deref(),
        Some("https://github.com/rust-lang/rust")
    );
    assert!(opened.close_launcher);
    assert!(
        host.execute(
            "missing",
            "open",
            "https://github.com",
            CancellationToken::new()
        )
        .await
        .is_err()
    );

    host.register_plugin_dir(&alt_dir).unwrap();
    let global = host.query(query(None, "z"), CancellationToken::new()).await;
    let opens = global
        .iter()
        .filter(|item| item.title == "Open GitHub")
        .count();
    assert!(opens >= 2, "global query ran {opens} plugins");

    let broken = root.path().join("broken");
    std::fs::create_dir_all(&broken).unwrap();
    write_manifest(&broken, "broken", "broken", "missing.wasm");
    host.register_plugin_dir(&broken).unwrap();
    assert_eq!(host.static_triggers().len(), 3);
    let skipped = host
        .query(query(Some("other"), "zzzz"), CancellationToken::new())
        .await;
    assert!(skipped.is_empty());
    let failed = host
        .query(query(Some("broken"), "zzzz"), CancellationToken::new())
        .await;
    assert!(failed.is_empty());

    let cancel = CancellationToken::new();
    cancel.cancel();
    let started = Instant::now();
    let cancelled = host.query(query(Some("gh"), "tokio"), cancel).await;
    assert!(cancelled.is_empty());
    assert!(started.elapsed() < Duration::from_millis(500));

    host.close().await;
}
