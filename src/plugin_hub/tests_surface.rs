use spark_plugin_host::PluginManifest;

use super::surface::{
    context_actions_from_manifests, ring_tools_from_manifests, view_modes_from_manifests,
};

fn manifest(json: &str) -> PluginManifest {
    serde_json::from_str(json).expect("manifest json")
}

#[test]
fn directory_ring_keeps_files_first_and_splits_package_tools() {
    let grep = manifest(
        r#"{"id":"live-grep","name":"Live Grep","version":"0","description":"","entry":"a.wasm","trigger":"rg","icon_key":"search","accent_hex":"F97316","placeholder":"","context":{"scopes":["directory"],"tab_order":5}}"#,
    );
    let pkg = manifest(
        r#"{"id":"pkg-registry","name":"Package Registry","version":"0","description":"","entry":"a.wasm","trigger":"crate","aliases":["npm"],"icon_key":"package","accent_hex":"F59E0B","placeholder":"","context":{"scopes":["selection"],"filenames":["Cargo.toml","package.json"],"tab_order":15}}"#,
    );
    let top = manifest(
        r#"{"id":"process-manager","name":"Process Manager","version":"0","description":"","entry":"a.wasm","trigger":"top","icon_key":"process","accent_hex":"FF453A","placeholder":"","context":{"scopes":[],"tab_order":10},"views":{"default":"cpu","modes":[{"id":"cpu","label":"CPU"},{"id":"memory","label":"Memory"}]}}"#,
    );
    let dir = std::env::temp_dir().join(format!("spark-ring-manifest-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("Cargo.toml"), b"[package]\n").unwrap();
    let tools = ring_tools_from_manifests(&[grep, pkg, top.clone()], &dir);
    let ids: Vec<_> = tools.iter().map(|tool| tool.id.as_str()).collect();
    assert_eq!(ids, ["files", "rg", "crate"]);
    let (default_id, modes) = view_modes_from_manifests(std::slice::from_ref(&top), "top").unwrap();
    assert_eq!(default_id, "cpu");
    assert_eq!(modes.len(), 2);
    let actions = context_actions_from_manifests(
        &[manifest(
            r#"{"id":"live-grep","name":"Live Grep","version":"0","description":"","entry":"a.wasm","trigger":"rg","icon_key":"search","accent_hex":"F97316","placeholder":"","provides":{"context_actions":[{"id":"search-here","label":"Search in Folder","targets":["directory"]}]}}"#,
        )],
        "folder",
        "notes.txt",
        None,
    );
    assert_eq!(actions[0].label, "Search in Folder");
    assert!(actions[0].action_id.is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}
