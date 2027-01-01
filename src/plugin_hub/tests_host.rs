use std::sync::Arc;

use spark_core::{AsyncPluginProvider, QueryContext};
use spark_plugin_host::WasmPluginHost;
use tokio_util::sync::CancellationToken;

use super::tests::TestTemp;
use super::*;

const LINUX_TOOLS: &str = r##"
id = "linux-tools"
name = "Linux Tools"
version = "0.2.0"
description = "Preview and OCR on Linux and Windows"
entry = "linux_tools.wasm"
trigger = "lt"
icon_key = "plugin"
accent_hex = "#111111"
placeholder = "tools"
enabled_on = ["linux", "windows"]

[permissions]
capabilities = ["fs:read", "http"]
allowed_domains = ["api.github.com"]
allowed_paths = ["$ACTIVE_CONTEXT"]

[provides.preview]
platforms = ["linux", "windows"]
filenames = ["Cargo.toml"]
extensions = ["pem", "crt"]

[provides.ocr]
platforms = ["linux", "windows"]
"##;

const NOTES: &str = r##"
id = "notes"
name = "Notes"
version = "0.2.0"
description = "Notes"
entry = "notes.wasm"
trigger = "notes"
icon_key = "note"
accent_hex = "#222222"
placeholder = "notes"
"##;

const CASE_PLUGIN: &str = r##"
id = "case-converter"
name = "Case Converter"
version = "0.2.0"
description = "WASM case converter"
entry = "spark_plugin_case.wasm"
trigger = "case"
icon_key = "code"
accent_hex = "#06B6D4"
placeholder = "case"
"##;

fn host(config: &Path) -> Arc<WasmPluginHost> {
    Arc::new(
        WasmPluginHost::new(
            vec![config.join("plugins")],
            config.join("cache"),
            config.join("data"),
        )
        .expect("wasm host"),
    )
}

fn write_plugin(config: &Path, id: &str, manifest: &str, wasm: bool) {
    let dir = config.join("plugins").join(id);
    std::fs::create_dir_all(&dir).expect("plugin dir");
    std::fs::write(dir.join("spark-plugin.toml"), manifest).expect("manifest");
    if !(wasm) {
        return;
    }
    std::fs::write(dir.join("spark_plugin_case.wasm"), b"not-a-real-component").expect("wasm");
}

#[test]
fn per_os_overrides_and_legacy_disabled_survive_reload() {
    let dir = TestTemp::new("spark-hub-overrides");
    let config = dir.join("config");
    write_plugin(&config, "linux-tools", LINUX_TOOLS, false);
    write_plugin(&config, "notes", NOTES, false);
    std::fs::write(
        config.join("plugins_state.json"),
        r#"{"clipboard":false,"disabled":["notes"],"linux-tools":false,"overrides":{"linux-tools":true}}"#,
    )
    .expect("state");
    let hub = PluginHub::new(config.clone(), Some(host(&config)));
    assert!(
        !hub.is_core_enabled("clipboard"),
        "flat legacy false still disables core plugins"
    );
    let linux = hub
        .list_cards()
        .into_iter()
        .find(|card| card.id == "linux-tools")
        .expect("linux tools");
    assert!(
        linux.enabled,
        "explicit override enables a default-off plugin"
    );
    assert!(linux.permissions.contains("http (api.github.com)"));
    assert!(linux.permissions.contains("fs:read ($ACTIVE_CONTEXT)"));
    assert!(linux.permissions.contains("preview"));
    assert!(linux.permissions.contains("ocr"));
    let notes = hub
        .list_cards()
        .into_iter()
        .find(|card| card.id == "notes")
        .expect("notes");
    assert!(!notes.enabled, "legacy disabled list turns a plugin off");
    assert_eq!(notes.permissions, "No host permissions");

    hub.set_enabled("linux-tools", false, None)
        .expect("persist override");
    let saved = std::fs::read_to_string(config.join("plugins_state.json")).expect("read state");
    assert!(saved.contains("\"overrides\""));
    let reloaded = PluginHub::new(dir.join("config"), Some(host(&dir.join("config"))));
    let linux = reloaded
        .list_cards()
        .into_iter()
        .find(|card| card.id == "linux-tools")
        .expect("reloaded");
    assert!(!linux.enabled);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn preview_registry_includes_wasm_providers() {
    let dir = TestTemp::new("spark-hub-preview");
    let config = dir.join("config");
    write_plugin(&config, "linux-tools", LINUX_TOOLS, false);
    let hub = PluginHub::new(dir.join("config"), Some(host(&dir.join("config"))));
    let registry = hub.preview_registry();
    let providers = registry.list_providers(spark_core::PreviewPlatform::current());
    assert!(
        providers.iter().any(|provider| {
            provider.id == "linux-tools"
                && provider.filenames.iter().any(|name| name == "Cargo.toml")
        }),
        "wasm preview provider should join the registry"
    );
    hub.set_active_context(
        Some(dir.join("project")),
        vec![dir.join("project/Cargo.toml")],
    );
    hub.set_active_browser_context(
        Some("com.apple.Safari".to_string()),
        Some(ActiveBrowserTab {
            browser_id: "safari".to_string(),
            browser_name: "Safari".to_string(),
            bundle_id: "com.apple.Safari".to_string(),
            title: "Spark".to_string(),
            url: "https://example.com".to_string(),
        }),
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn compiled_wasm_replaces_builtin_and_missing_wasm_does_not() {
    let dir = TestTemp::new("spark-hub-dedupe");
    let config = dir.join("config");
    write_plugin(&config, "case-converter", CASE_PLUGIN, false);
    let missing = PluginHub::new(config.clone(), Some(host(&config)));
    let builtin = missing
        .list_cards()
        .into_iter()
        .filter(|card| card.id == "case-converter")
        .collect::<Vec<_>>();
    assert_eq!(builtin.len(), 1);
    assert_ne!(builtin[0].category, "wasm");
    assert!(missing.wasm_backed_ids().is_empty());

    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("runtime");
    let case_query = QueryContext {
        generation: 1,
        raw_query: "case hello".to_string(),
        trigger: Some("case".to_string()),
        terms: "hello".to_string(),
        limit: 8,
    };
    let builtin_items = runtime.block_on(AsyncPluginProvider::query(
        &missing,
        case_query.clone(),
        CancellationToken::new(),
    ));
    assert!(
        builtin_items
            .iter()
            .any(|item| item.id.starts_with("case-converter:")),
        "missing wasm must keep the built-in converter"
    );
    let outcome = runtime
        .block_on(AsyncPluginProvider::execute(
            &missing,
            "case-converter",
            "copy",
            "",
            CancellationToken::new(),
        ))
        .expect_err("builtin rejects unknown actions");
    assert!(outcome.to_string().contains("unsupported case action"));

    write_plugin(&config, "case-converter", CASE_PLUGIN, true);
    let hub = PluginHub::new(config.clone(), Some(host(&config)));
    let cards = hub
        .list_cards()
        .into_iter()
        .filter(|card| card.id == "case-converter")
        .collect::<Vec<_>>();
    assert_eq!(cards.len(), 1);
    assert_eq!(cards[0].category, "wasm");
    assert_eq!(cards[0].permissions, "No host permissions");
    let triggers = AsyncPluginProvider::static_triggers(&hub);
    assert_eq!(
        triggers
            .iter()
            .filter(|meta| meta.plugin_id.eq_ignore_ascii_case("case-converter"))
            .count(),
        1
    );

    let items = runtime.block_on(AsyncPluginProvider::query(
        &hub,
        case_query,
        CancellationToken::new(),
    ));
    assert!(
        items
            .iter()
            .all(|item| !item.id.starts_with("case-converter:")),
        "builtin case results must be hidden once the wasm binary exists"
    );
    let err = runtime
        .block_on(AsyncPluginProvider::execute(
            &hub,
            "case-converter",
            "copy",
            "",
            CancellationToken::new(),
        ))
        .expect_err("invalid wasm");
    assert!(
        !err.to_string().contains("unsupported case action"),
        "execute should reach the wasm host, got {err}"
    );

    let _ = std::fs::remove_dir_all(&dir);
}
