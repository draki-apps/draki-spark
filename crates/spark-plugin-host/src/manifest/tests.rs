use std::fs;

use super::*;

const SAMPLE: &str = r##"
id = "github"
name = "GitHub"
version = "0.1.0"
description = "Search GitHub repositories, issues, and pull requests"
entry = "spark_plugin_github.wasm"
trigger = "gh"
icon_key = "github"
accent_hex = "#24292F"
placeholder = "Search GitHub repos or type issue:<query>..."
debounce_ms = 180

[permissions]
allowed_domains = ["api.github.com"]
max_memory_mb = 64
"##;

const WIT02: &str = r##"
id = "cargo-preview"
name = "Cargo Preview"
version = "0.2.0"
description = "Preview Cargo manifests"
entry = "cargo_preview.wasm"
trigger = "cargo"
icon_key = "crate"
accent_hex = "#F74C00"
placeholder = "Cargo"
priority = 12
enabled_on = ["Linux", "Windows"]

[permissions]
capabilities = ["fs:read", "exec", "preview:read"]
allowed_domains = ["api.github.com"]
allowed_commands = ["docker"]
allowed_paths = ["$ACTIVE_CONTEXT"]
max_memory_mb = 32

[provides.preview]
platforms = ["macos", "linux", "windows"]
filenames = ["Cargo.toml"]
priority = 70

[provides.ocr]
platforms = ["linux", "windows"]
priority = 55
"##;

#[test]
fn parses_trigger_metadata_without_wasm() {
    let dir = tempfile::tempdir().unwrap();
    let manifest_path = dir.path().join("spark-plugin.toml");
    fs::write(&manifest_path, SAMPLE).unwrap();
    let record = load_plugin_path(dir.path()).unwrap();
    assert_eq!(record.manifest.id, "github");
    assert_eq!(record.manifest.permissions.max_memory_mb, 64);
    assert_eq!(
        record.manifest.permissions.allowed_domains,
        vec!["api.github.com".to_string()]
    );
    assert!(record.manifest.is_enabled_by_default_on("macos"));
    assert_eq!(
        record.manifest.effective_capabilities(),
        vec!["http".to_string()]
    );
    assert_eq!(
        record.manifest.permission_badges(),
        vec!["http (api.github.com)".to_string()]
    );
    let meta = record.manifest.to_trigger_meta();
    assert_eq!(meta.trigger, "gh");
    assert_eq!(meta.debounce_ms, 180);
    assert_eq!(meta.accent_hex, "#24292F");
    let found = discover_plugins(&[dir.path().to_path_buf()]);
    assert_eq!(found.len(), 1);
    assert!(!found[0].wasm_path.exists());
}

#[test]
fn parses_wit_020_capabilities_provides_and_badges() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("spark-plugin.toml"), WIT02).unwrap();
    let manifest = load_plugin_path(dir.path()).unwrap().manifest;
    assert_eq!(manifest.priority, 12);
    assert!(!manifest.is_enabled_by_default_on("macos"));
    assert!(manifest.is_enabled_by_default_on("LINUX"));
    assert!(manifest.enabled_on.is_empty() || !manifest.is_enabled_by_default_on(""));
    assert_eq!(manifest.provides.preview.as_ref().unwrap().priority, 70);
    assert_eq!(manifest.provides.ocr.as_ref().unwrap().priority, 55);
    assert_eq!(
        manifest.effective_capabilities(),
        vec![
            "exec".to_string(),
            "fs:read".to_string(),
            "http".to_string(),
            "preview:read".to_string()
        ]
    );
    assert_eq!(
        manifest.permission_badges(),
        vec![
            "exec (docker)".to_string(),
            "fs:read ($ACTIVE_CONTEXT)".to_string(),
            "http (api.github.com)".to_string(),
            "preview:read".to_string(),
            "preview (Cargo.toml · macos/linux/windows)".to_string(),
            "ocr (linux/windows)".to_string(),
        ]
    );
}

#[test]
fn empty_enabled_on_matches_every_os() {
    let mut manifest = load_inline(SAMPLE);
    manifest.enabled_on.clear();
    assert!(manifest.is_enabled_by_default_on("haiku"));
}

#[test]
fn prefers_wasm_beside_manifest_then_release_target() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("spark-plugin.toml"), SAMPLE).unwrap();
    let release = dir
        .path()
        .join("target/wasm32-wasip2/release/spark_plugin_github.wasm");
    fs::create_dir_all(release.parent().unwrap()).unwrap();
    fs::write(&release, b"release").unwrap();
    let found = discover_plugins(&[dir.path().to_path_buf()]);
    assert_eq!(found[0].wasm_path, release);

    fs::write(dir.path().join("spark_plugin_github.wasm"), b"direct").unwrap();
    let found = discover_plugins(&[dir.path().to_path_buf()]);
    assert_eq!(
        found[0].wasm_path,
        dir.path().join("spark_plugin_github.wasm")
    );
}

#[test]
fn resolves_workspace_target_above_the_plugin_directory() {
    let workspace = tempfile::tempdir().unwrap();
    let plugin = workspace.path().join("plugins").join("demo");
    fs::create_dir_all(&plugin).unwrap();
    fs::write(
        plugin.join("spark-plugin.toml"),
        SAMPLE.replace("spark_plugin_github.wasm", "demo.wasm"),
    )
    .unwrap();
    let release = workspace
        .path()
        .join("plugins/target/wasm32-wasip2/release/demo.wasm");
    fs::create_dir_all(release.parent().unwrap()).unwrap();
    fs::write(&release, b"workspace").unwrap();
    let found = discover_plugins(std::slice::from_ref(&plugin));
    assert_eq!(found[0].wasm_path, release);

    let debug = workspace
        .path()
        .join("plugins/target/wasm32-wasip2/debug/demo.wasm");
    fs::create_dir_all(debug.parent().unwrap()).unwrap();
    fs::write(&debug, b"debug").unwrap();
    fs::remove_file(&release).unwrap();
    let found = discover_plugins(std::slice::from_ref(&plugin));
    assert_eq!(found[0].wasm_path, debug);
}

fn load_inline(text: &str) -> PluginManifest {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("spark-plugin.toml"), text).unwrap();
    load_plugin_path(dir.path()).unwrap().manifest
}
