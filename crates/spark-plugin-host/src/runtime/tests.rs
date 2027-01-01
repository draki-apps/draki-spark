use std::fs;

use spark_core::{ItemAction, ItemControl, SearchItem};
use spark_plugin_sdk::util::HostOs;
use spark_preview::PreviewPlatform;

use super::WasmPluginHost;
use super::draki::spark_plugin::types::{self, ActionKind};
use super::host_secrets::{legacy_secret_service, secret_service};
use super::mapping::{map_action, map_outcome, map_result, sort_scored};

const LINUX_PLUGIN: &str = r##"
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

[provides.preview]
platforms = ["linux", "windows"]
filenames = ["Cargo.toml"]

[provides.ocr]
platforms = ["linux", "windows"]
"##;

const ALWAYS: &str = r##"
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

#[test]
fn user_override_beats_enabled_on_and_can_be_cleared() {
    let host = host_with(&[("linux-tools", LINUX_PLUGIN), ("notes", ALWAYS)]);
    if cfg!(target_os = "macos") {
        assert!(!host.is_enabled("linux-tools"));
        assert!(host.is_enabled("notes"));
    }
    assert!(!host.is_enabled("LINUX-TOOLS") || !cfg!(target_os = "macos"));
    host.set_enabled("linux-tools", true);
    assert!(host.is_enabled("linux-tools"));
    host.set_enabled("notes", false);
    assert!(!host.is_enabled("notes"));
    assert_eq!(
        host.user_overrides_snapshot().get("linux-tools"),
        Some(&true)
    );
    assert_eq!(host.user_overrides_snapshot().get("notes"), Some(&false));
    host.clear_override("linux-tools");
    host.clear_override("notes");
    assert!(host.user_overrides_snapshot().is_empty());
    assert!(host.is_enabled("notes"));
}

#[test]
fn preview_and_ocr_registries_follow_platform_defaults_and_overrides() {
    let host = host_with(&[("linux-tools", LINUX_PLUGIN)]);
    let preview = host.build_preview_registry();
    let macos = preview
        .list_providers(PreviewPlatform::Macos)
        .into_iter()
        .find(|provider| provider.id == "linux-tools")
        .unwrap();
    assert!(!macos.enabled);
    assert!(!macos.default_enabled);
    assert_eq!(macos.priority, 60);
    assert_eq!(macos.filenames, vec!["Cargo.toml".to_string()]);
    let linux = preview
        .list_providers(PreviewPlatform::Linux)
        .into_iter()
        .find(|provider| provider.id == "linux-tools")
        .unwrap();
    assert!(linux.enabled);

    let ocr = host.build_ocr_registry();
    assert!(!ocr.is_enabled("linux-tools", HostOs::Macos));
    assert!(ocr.is_enabled("linux-tools", HostOs::Linux));
    assert!(ocr.is_enabled("linux-tools", HostOs::Windows));

    host.set_enabled("linux-tools", true);
    let preview = host.build_preview_registry();
    let macos = preview
        .list_providers(PreviewPlatform::Macos)
        .into_iter()
        .find(|provider| provider.id == "linux-tools")
        .unwrap();
    assert!(macos.enabled);
    assert!(
        host.build_ocr_registry()
            .is_enabled("linux-tools", HostOs::Macos)
    );
    assert_eq!(host.preview_providers().len(), 1);
}

#[test]
fn maps_new_actions_controls_outcome_and_priority() {
    let action = types::ItemAction {
        id: "open-app".to_string(),
        label: "Open".to_string(),
        shortcut_hint: String::new(),
        icon_key: None,
        kind: ActionKind::OpenWithApp,
        target: "/tmp/file".to_string(),
        app_name: Some("Safari".to_string()),
    };
    assert!(matches!(
        map_action("demo", &action),
        ItemAction::OpenWithApp { path, app } if path == "/tmp/file" && app == "Safari"
    ));
    let paste = types::ItemAction {
        kind: ActionKind::PasteText,
        target: "hello".to_string(),
        app_name: None,
        icon_key: Some("custom".to_string()),
        ..action.clone()
    };
    let item = types::ResultItem {
        id: "row".to_string(),
        title: "Row".to_string(),
        subtitle: String::new(),
        icon_key: "plugin".to_string(),
        badge: None,
        path: None,
        preview_text: None,
        autocomplete: None,
        score: 3,
        primary_action: paste.clone(),
        secondary_actions: vec![paste.clone()],
        control: Some(types::ItemControl::Toggle(types::ToggleControl {
            checked: true,
            action: paste.clone(),
        })),
    };
    let mapped = map_result("demo", item);
    assert!(matches!(
        mapped.primary_action,
        ItemAction::PasteText { .. }
    ));
    assert_eq!(
        mapped.secondary_actions[0].icon_key.as_deref(),
        Some("custom")
    );
    assert!(matches!(
        mapped.control,
        Some(ItemControl::Toggle { checked: true, .. })
    ));
    let outcome = map_outcome(types::ActionOutcome {
        close_launcher: true,
        toast: None,
        copy_text: None,
        open_url: None,
        replace_query: None,
        refresh_results: true,
    });
    assert!(outcome.refresh_results);
    let mut rows = vec![
        (0, scored("b", 5)),
        (10, scored("a", 5)),
        (1, scored("c", 9)),
    ];
    sort_scored(&mut rows);
    let ids: Vec<_> = rows.iter().map(|(_, row)| row.id.as_str()).collect();
    assert_eq!(ids, vec!["c", "a", "b"]);
}

#[test]
fn bdd_fixture_host_os_overrides_enabled_on_defaults() {
    use spark_core::AsyncPluginProvider;
    use spark_core::bdd_fixture::{BddFixture, with_test_fixture};

    let host = host_with(&[("linux-tools", LINUX_PLUGIN), ("notes", ALWAYS)]);
    with_test_fixture(
        BddFixture {
            host_os: Some("macos".to_owned()),
            ..BddFixture::default()
        },
        || {
            assert!(!host.is_enabled("linux-tools"));
            assert!(host.is_enabled("notes"));
            let triggers: Vec<_> = host
                .static_triggers()
                .into_iter()
                .map(|meta| meta.trigger)
                .collect();
            assert!(!triggers.iter().any(|trigger| trigger == "lt"));
            assert!(triggers.iter().any(|trigger| trigger == "notes"));

            // Explicit user override still beats `host_os` platform default.
            host.set_enabled("linux-tools", true);
            assert!(host.is_enabled("linux-tools"));
            assert!(
                host.static_triggers()
                    .iter()
                    .any(|meta| meta.trigger == "lt")
            );
            host.clear_override("linux-tools");
        },
    );
    for os in ["linux", "windows"] {
        with_test_fixture(
            BddFixture {
                host_os: Some(os.to_owned()),
                ..BddFixture::default()
            },
            || {
                assert!(host.is_enabled("linux-tools"), "expected enabled on {os}");
                assert!(host.is_enabled("notes"));
                assert!(
                    host.static_triggers()
                        .iter()
                        .any(|meta| meta.trigger == "lt"),
                    "expected static trigger `lt` on {os}"
                );
            },
        );
    }
}

#[test]
fn totp_vault_reads_through_the_legacy_secret_service() {
    assert_eq!(
        secret_service("totp-vault"),
        "dev.draki.spark.plugin.totp-vault"
    );
    assert_eq!(
        legacy_secret_service("totp-vault"),
        Some("dev.draki.spark.totp")
    );
    assert_eq!(legacy_secret_service("github"), None);
    assert_eq!(secret_service("github"), "dev.draki.spark.plugin.github");
}

fn scored(id: &str, score: i64) -> SearchItem {
    SearchItem {
        id: id.to_string(),
        title: id.to_string(),
        subtitle: String::new(),
        kind: spark_core::ItemKind::Plugin,
        icon_key: "plugin".to_string(),
        path: None,
        preview_text: None,
        badge: None,
        autocomplete: None,
        score,
        primary_action: ItemAction::CopyText {
            text: id.to_string(),
        },
        secondary_actions: Vec::new(),
        control: None,
    }
}

fn host_with(plugins: &[(&str, &str)]) -> WasmPluginHost {
    let root = tempfile::tempdir().unwrap();
    let mut dirs = Vec::new();
    for (name, manifest) in plugins {
        let dir = root.path().join(name);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("spark-plugin.toml"), manifest).unwrap();
        dirs.push(dir);
    }
    WasmPluginHost::new(dirs, root.path().join("cache"), root.path().join("data")).unwrap()
}

#[test]
fn triggers_cache_reuses_arc_and_invalidates_on_mutations() {
    use spark_core::AsyncPluginProvider;
    use std::sync::Arc;

    let extra = r##"
id = "extra"
name = "Extra"
version = "0.1.0"
description = "Extra"
entry = "extra.wasm"
trigger = "ext"
aliases = ["ex"]
icon_key = "plugin"
accent_hex = "#336699"
placeholder = "extra"
"##;

    let host = host_with(&[("notes", ALWAYS)]);
    let first = host.cached_static_triggers();
    let second = host.cached_static_triggers();
    assert!(
        Arc::ptr_eq(&first, &second),
        "repeated lookups without mutation must share the cached Arc"
    );
    assert_eq!(*first, host.static_triggers());
    assert_eq!(first.len(), 1);
    assert_eq!(first[0].trigger, "notes");

    // Toggling `set_enabled` invalidates the cache immediately.
    host.set_enabled("notes", false);
    let disabled = host.cached_static_triggers();
    assert!(!Arc::ptr_eq(&first, &disabled));
    assert!(disabled.is_empty());
    assert!(host.static_triggers().is_empty());

    // `clear_override` invalidates and restores the default enabled state.
    host.clear_override("notes");
    let restored = host.cached_static_triggers();
    assert!(!Arc::ptr_eq(&disabled, &restored));
    assert_eq!(restored.len(), 1);
    assert_eq!(restored[0].trigger, "notes");
    let restored_hit = host.cached_static_triggers();
    assert!(Arc::ptr_eq(&restored, &restored_hit));

    // `register_plugin_dir` invalidates and includes new triggers + aliases sorted by id.
    let tmp = tempfile::tempdir().unwrap();
    let extra_dir = tmp.path().join("extra");
    fs::create_dir_all(&extra_dir).unwrap();
    fs::write(extra_dir.join("spark-plugin.toml"), extra).unwrap();
    host.register_plugin_dir(&extra_dir).unwrap();

    let after_register = host.cached_static_triggers();
    assert!(!Arc::ptr_eq(&restored, &after_register));
    let names: Vec<_> = after_register
        .iter()
        .map(|meta| meta.trigger.as_str())
        .collect();
    assert_eq!(names, vec!["ext", "ex", "notes"]);
}
