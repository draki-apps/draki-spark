//! End-to-end verification that all five bundled data-only WASM components load and run
//! asynchronously inside `WasmPluginHost`, enforce lazy `global = false`, respect aliases,
//! and stay completely dormant when toggled off.

use std::path::PathBuf;

use spark_core::{AsyncClose, AsyncPluginProvider, QueryContext};
use spark_plugin_host::WasmPluginHost;
use tokio_util::sync::CancellationToken;

fn plugins_root() -> PathBuf {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    manifest_dir
        .canonicalize()
        .unwrap_or(manifest_dir)
        .join("../../plugins")
}

fn ctx(trigger: Option<&str>, terms: &str) -> QueryContext {
    QueryContext {
        generation: 1,
        raw_query: match trigger {
            Some(trigger) if terms.is_empty() => trigger.to_string(),
            Some(trigger) => format!("{trigger} {terms}"),
            None => terms.to_string(),
        },
        trigger: trigger.map(str::to_string),
        terms: terms.to_string(),
        limit: 20,
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn all_five_bundled_wasm_plugins_query_alias_toggle_and_stay_lazy() {
    let root = tempfile::tempdir().expect("tempdir");
    let host = WasmPluginHost::new(
        vec![plugins_root()],
        root.path().join("cache"),
        root.path().join("data"),
    )
    .expect("wasm host");

    let manifests = host.loaded_manifests();
    let ids: Vec<&str> = manifests.iter().map(|m| m.id.as_str()).collect();
    for expected in ["ai", "devtools", "emoji", "github", "translate"] {
        assert!(
            ids.contains(&expected),
            "missing bundled plugin `{expected}` in {ids:?}"
        );
    }

    // All bundled plugins default to `global = false`, so plain global searches wake ZERO WASM.
    let global_items = host
        .query(ctx(None, "safari"), CancellationToken::new())
        .await;
    assert!(
        global_items.is_empty(),
        "trigger-only WASM plugins must stay dormant on global queries, got {global_items:?}"
    );

    // AI plugin responds to primary trigger `gpt` AND aliases (`grok`, `claude`, `gemini`, `ai`).
    let ai_gpt = host
        .query(
            ctx(Some("gpt"), "explain ownership"),
            CancellationToken::new(),
        )
        .await;
    assert!(!ai_gpt.is_empty(), "gpt trigger returned no items");

    let ai_grok = host
        .query(
            ctx(Some("grok"), "summarize diff"),
            CancellationToken::new(),
        )
        .await;
    assert!(!ai_grok.is_empty(), "grok alias returned no items");
    assert!(
        ai_grok[0].title.to_ascii_lowercase().contains("grok"),
        "expected Grok first for `grok` alias, got {:?}",
        ai_grok[0].title
    );

    // Emoji plugin supports bilingual English + Chinese queries offline.
    let emoji_zh = host
        .query(ctx(Some("em"), "火箭"), CancellationToken::new())
        .await;
    assert!(
        emoji_zh.iter().any(|item| item.title.contains('🚀')),
        "expected rocket emoji for 火箭, got {:?}",
        emoji_zh.iter().map(|i| &i.title).collect::<Vec<_>>()
    );

    // DevTools plugin executes offline transforms (b64, uuid).
    let dev_b64 = host
        .query(ctx(Some("dev"), "b64 hello"), CancellationToken::new())
        .await;
    assert!(
        dev_b64.iter().any(|item| item.title.contains("aGVsbG8=")),
        "expected base64 output aGVsbG8=, got {:?}",
        dev_b64.iter().map(|i| &i.title).collect::<Vec<_>>()
    );

    // Translate plugin always provides offline fallback links even without network.
    let tr = host
        .query(ctx(Some("tr"), "hello"), CancellationToken::new())
        .await;
    assert!(
        tr.iter().any(|item| item.id == "translate:tr-google"
            && matches!(
                &item.primary_action,
                spark_core::ItemAction::OpenUrl { url } if url.contains("text=hello")
            )),
        "expected Google Translate fallback, got {tr:?}"
    );
    assert!(
        tr.iter().any(|item| item.id == "translate:tr-deepl"),
        "expected DeepL fallback, got {tr:?}"
    );

    // Disabling a WASM plugin removes it from static_triggers, returns empty on query,
    // and fails execute specifically because the plugin is disabled (tested on `ai`,
    // whose `set_default_model` action succeeds while enabled).
    let enabled_exec = host
        .execute("ai", "set_default_model", "o3", CancellationToken::new())
        .await
        .expect("enabled ai plugin execute must succeed");
    assert!(enabled_exec.toast.is_some());

    host.set_enabled("ai", false);
    assert!(
        !host
            .static_triggers()
            .iter()
            .any(|meta| meta.plugin_id == "ai")
    );
    let disabled_ai = host
        .query(ctx(Some("gpt"), "hello"), CancellationToken::new())
        .await;
    assert!(disabled_ai.is_empty());
    let err = host
        .execute("ai", "set_default_model", "gpt-5", CancellationToken::new())
        .await
        .expect_err("disabled plugin execution must fail");
    assert!(
        err.to_string().contains("is disabled"),
        "expected disabled error, got: {err:#}"
    );

    host.close().await;
}
