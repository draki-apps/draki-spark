use std::path::PathBuf;
use std::time::Duration;

use crate::manifest::{PluginManifest, discover_plugins};

use super::{EXECUTE_TIMEOUT, INTERACTIVE_EXECUTE_TIMEOUT, QUERY_TIMEOUT, execute_timeout_for};

fn manifest_with_caps(caps: &[&str]) -> PluginManifest {
    let quoted = caps
        .iter()
        .map(|cap| format!("\"{cap}\""))
        .collect::<Vec<_>>()
        .join(", ");
    let raw = format!(
        "id = \"demo\"\nname = \"Demo\"\nversion = \"0.1.0\"\ndescription = \"d\"\n\
         entry = \"demo.wasm\"\ntrigger = \"dm\"\nicon_key = \"plugin\"\n\
         accent_hex = \"#111111\"\nplaceholder = \"d\"\n\n\
         [permissions]\ncapabilities = [{quoted}]\n"
    );
    toml::from_str(&raw).expect("parse manifest")
}

#[test]
fn timeout_selection_splits_query_execute_and_interactive_capabilities() {
    assert_eq!(QUERY_TIMEOUT, Duration::from_secs(4));
    assert_eq!(EXECUTE_TIMEOUT, Duration::from_secs(30));
    assert_eq!(INTERACTIVE_EXECUTE_TIMEOUT, Duration::from_secs(120));

    assert_eq!(
        execute_timeout_for(&manifest_with_caps(&[])),
        EXECUTE_TIMEOUT
    );
    assert_eq!(
        execute_timeout_for(&manifest_with_caps(&["exec", "fs:write", "media:pdf"])),
        EXECUTE_TIMEOUT
    );
    assert_eq!(
        execute_timeout_for(&manifest_with_caps(&[" MEDIA:CAPTURE "])),
        INTERACTIVE_EXECUTE_TIMEOUT
    );
    assert_eq!(
        execute_timeout_for(&manifest_with_caps(&["Media:Eyedropper"])),
        INTERACTIVE_EXECUTE_TIMEOUT
    );

    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../plugins");
    let records = discover_plugins(&[root]);
    let timeout_of = |id: &str| {
        let record = records
            .iter()
            .find(|item| item.manifest.id == id)
            .unwrap_or_else(|| panic!("missing bundled plugin {id}"));
        execute_timeout_for(&record.manifest)
    };
    assert_eq!(timeout_of("ocr-qr"), INTERACTIVE_EXECUTE_TIMEOUT);
    assert_eq!(timeout_of("color-picker"), INTERACTIVE_EXECUTE_TIMEOUT);
    for non_interactive in [
        "pdf-tools",
        "archive-compress",
        "docker-manager",
        "k8s-manager",
        "totp-vault",
    ] {
        assert_eq!(
            timeout_of(non_interactive),
            EXECUTE_TIMEOUT,
            "{non_interactive}"
        );
    }
}

#[test]
fn bundled_manifests_enforce_tmux_os_gate_fs_read_and_valid_context_actions() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../plugins");
    let records = discover_plugins(&[root]);
    let find = |id: &str| {
        &records
            .iter()
            .find(|record| record.manifest.id == id)
            .unwrap_or_else(|| panic!("missing {id}"))
            .manifest
    };

    let tmux = find("tmux");
    assert!(tmux.is_enabled_by_default_on("macos"));
    assert!(tmux.is_enabled_by_default_on("linux"));
    assert!(!tmux.is_enabled_by_default_on("windows"));

    assert!(
        find("qr-code")
            .effective_capabilities()
            .iter()
            .any(|cap| cap == "fs:read")
    );
    assert!(
        find("process-manager")
            .effective_capabilities()
            .iter()
            .any(|cap| cap == "fs:read")
    );
    assert_eq!(
        find("image-tools")
            .global_match
            .as_ref()
            .unwrap()
            .extensions,
        vec!["png", "jpg", "jpeg", "webp"]
    );

    for record in &records {
        let id = record.manifest.id.as_str();
        for action in &record.manifest.provides.context_actions {
            assert!(
                !action.targets.is_empty(),
                "{id}: context action `{}` has empty targets",
                action.id
            );
            if action.action_id.as_deref().unwrap_or("").is_empty() {
                assert_eq!(
                    (id, action.id.as_str()),
                    ("live-grep", "search-here"),
                    "unexpected empty action_id on {id}:{}",
                    action.id
                );
            }
        }
    }
    for cleared in [
        "docker-manager",
        "k8s-manager",
        "process-manager",
        "jwt-cert",
    ] {
        assert!(
            find(cleared).provides.context_actions.is_empty(),
            "{cleared} still declares stale context_actions"
        );
    }
}
