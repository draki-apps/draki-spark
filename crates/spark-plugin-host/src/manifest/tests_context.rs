use std::fs;

use super::*;

const TERMINAL_PROVIDER: &str = r##"
id = "tmux-demo"
name = "tmux Demo"
version = "0.2.0"
description = "Resolve tmux pane directories"
entry = "tmux_demo.wasm"
trigger = "tmuxd"
icon_key = "terminal"
accent_hex = "#1BB91F"
placeholder = "tmux"

[permissions]
capabilities = ["exec"]
allowed_commands = ["tmux", "ps"]

[provides.context_provider]
platforms = ["macos", "Linux"]
bundles = ["com.mitchellh.ghostty", "com.apple.Terminal"]
bundle_prefixes = ["dev.warp."]
app_names = ["Ghostty", "Terminal", "Warp", "kitty"]
priority = 80
"##;

fn load(text: &str) -> PluginManifest {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("spark-plugin.toml"), text).unwrap();
    load_plugin_path(dir.path()).unwrap().manifest
}

#[test]
fn parses_context_provider_section() {
    let manifest = load(TERMINAL_PROVIDER);
    let provider = manifest
        .provides
        .context_provider
        .expect("context provider");
    assert_eq!(provider.platforms, vec!["macos", "Linux"]);
    assert_eq!(provider.bundles.len(), 2);
    assert_eq!(provider.bundle_prefixes, vec!["dev.warp."]);
    assert_eq!(provider.priority, 80);
    assert!(manifest.provides.preview.is_none());
}

#[test]
fn context_provider_priority_defaults_to_seventy() {
    let text = TERMINAL_PROVIDER.replace("priority = 80\n", "");
    let provider = load(&text).provides.context_provider.unwrap();
    assert_eq!(provider.priority, 70);
    assert_eq!(ContextProviderCapabilityManifest::default().priority, 70);
}

#[test]
fn manifests_without_the_section_provide_no_context() {
    let text = TERMINAL_PROVIDER
        .split("[provides.context_provider]")
        .next()
        .unwrap()
        .to_string();
    assert!(load(&text).provides.context_provider.is_none());
}

#[test]
fn static_matching_checks_platform_bundle_prefix_and_name() {
    let provider = load(TERMINAL_PROVIDER).provides.context_provider.unwrap();
    assert!(provider.matches("macos", Some("com.mitchellh.ghostty"), None));
    assert!(provider.matches("darwin", Some("COM.MITCHELLH.GHOSTTY"), Some("x")));
    assert!(provider.matches("linux", Some("dev.warp.Warp-Stable"), None));
    assert!(provider.matches("macos", None, Some("kitty")));
    assert!(provider.matches("macos", Some("net.unknown"), Some("ghostty")));
    assert!(!provider.matches("windows", Some("com.mitchellh.ghostty"), None));
    assert!(!provider.matches("macos", Some("com.apple.Safari"), Some("Safari")));
    assert!(!provider.matches("macos", None, None));
    assert!(!provider.matches("macos", Some("  "), Some("")));
}

#[test]
fn empty_platforms_allow_every_os_but_empty_targets_claim_nothing() {
    let everywhere = ContextProviderCapabilityManifest {
        app_names: vec!["Ghostty".into()],
        ..ContextProviderCapabilityManifest::default()
    };
    for os in ["macos", "linux", "windows"] {
        assert!(everywhere.matches(os, None, Some("Ghostty")));
    }
    let nothing = ContextProviderCapabilityManifest::default();
    assert!(!nothing.matches("macos", Some("com.mitchellh.ghostty"), Some("Ghostty")));
}

#[test]
fn context_provider_badge_summarizes_targets_and_platforms() {
    let manifest = load(TERMINAL_PROVIDER);
    let badges = manifest.permission_badges();
    assert!(
        badges.contains(&"exec (tmux, ps)".to_string()),
        "{badges:?}"
    );
    assert!(
        badges.contains(&"context (Ghostty, Terminal, Warp +1 · macos/linux)".to_string()),
        "{badges:?}"
    );
    let bundles_only = ContextProviderCapabilityManifest {
        bundles: vec!["com.apple.Terminal".into()],
        ..ContextProviderCapabilityManifest::default()
    };
    assert_eq!(bundles_only.badge_targets(), vec!["com.apple.Terminal"]);
}

#[test]
fn context_providers_need_no_extra_os_permissions() {
    let (required, optional) = load(TERMINAL_PROVIDER).effective_os_permissions();
    assert!(required.is_empty(), "{required:?}");
    assert!(optional.is_empty(), "{optional:?}");
}

#[test]
fn bundled_tmux_plugin_claims_terminals_with_priority_eighty() {
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../plugins");
    let records = discover_plugins(&[root]);
    let tmux = records
        .iter()
        .find(|record| record.manifest.id == "tmux")
        .expect("bundled tmux plugin");
    assert!(!tmux.manifest.global, "tmux stays trigger-only");
    let provider = tmux.manifest.provides.context_provider.as_ref().unwrap();
    assert_eq!(provider.priority, 80);
    for bundle in [
        "com.mitchellh.ghostty",
        "com.googlecode.iterm2",
        "com.apple.Terminal",
        "dev.warp.Warp-Stable",
        "net.kovidgoyal.kitty",
        "org.kde.konsole",
    ] {
        assert!(provider.matches("macos", Some(bundle), None), "{bundle}");
    }
    assert!(provider.matches("linux", None, Some("Alacritty")));
    assert!(!provider.matches("windows", Some("com.mitchellh.ghostty"), None));
    assert!(!provider.matches("macos", Some("com.apple.finder"), Some("Finder")));
    let commands = &tmux.manifest.permissions.allowed_commands;
    for command in commands {
        assert!(matches!(command.as_str(), "tmux" | "ps"), "{command}");
    }
}
