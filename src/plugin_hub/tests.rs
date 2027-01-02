use std::sync::atomic::{AtomicU64, Ordering};

use super::*;

pub(super) struct TestTemp {
    path: PathBuf,
}

impl TestTemp {
    pub(super) fn new(prefix: &str) -> Self {
        static SEQ: AtomicU64 = AtomicU64::new(0);
        let seq = SEQ.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("{prefix}-{}-{seq}", std::process::id()));
        std::fs::create_dir_all(&path).expect("temp dir");
        Self { path }
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl std::ops::Deref for TestTemp {
    type Target = Path;

    fn deref(&self) -> &Path {
        &self.path
    }
}

impl AsRef<Path> for TestTemp {
    fn as_ref(&self) -> &Path {
        &self.path
    }
}

impl Drop for TestTemp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

#[test]
fn browser_sources_and_snippets_round_trip() {
    let dir = TestTemp::new("spark-settings-hub");
    let hub = PluginHub::new(dir.to_path_buf(), None);
    let sources = hub.list_browser_sources();
    assert_eq!(sources.len(), 7);
    assert!(sources.iter().all(|source| source.enabled));

    let updated = hub
        .set_browser_source_enabled("edge", false)
        .expect("disable edge");
    assert!(
        updated
            .iter()
            .any(|source| source.id == "edge" && !source.enabled)
    );
    assert!(
        hub.list_browser_sources()
            .iter()
            .any(|source| source.id == "edge" && !source.enabled)
    );
    assert!(
        hub.set_browser_source_enabled("opera", false)
            .unwrap_err()
            .to_string()
            .contains("unknown browser source")
    );

    assert!(hub.snippets_file_path().ends_with("snippets.json"));
    let created = hub
        .upsert_snippet(
            None,
            "Daily Standup".to_string(),
            vec!["standup".to_string(), " daily ".to_string()],
            "Date: {date}".to_string(),
        )
        .expect("create snippet");
    let saved = created
        .iter()
        .find(|snippet| snippet.name == "Daily Standup")
        .expect("new snippet");
    assert!(saved.keywords.iter().any(|keyword| keyword == "standup"));
    assert!(hub.snippets_file_path().is_file());

    let edited = hub
        .upsert_snippet(
            Some(saved.id.clone()),
            "Daily Standup".to_string(),
            vec!["standup".to_string()],
            "Date: {date}\n- Today:".to_string(),
        )
        .expect("edit snippet");
    assert!(
        edited
            .iter()
            .any(|snippet| { snippet.id == saved.id && snippet.body.contains("Today") })
    );

    let deleted = hub.delete_snippet(&saved.id).expect("delete snippet");
    assert!(deleted.iter().all(|snippet| snippet.id != saved.id));
    assert!(
        hub.list_snippets()
            .iter()
            .all(|snippet| snippet.id != saved.id)
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn grep_root_follows_the_active_directory() {
    let dir = TestTemp::new("spark-hub-grep");
    let hub = PluginHub::new(dir.join("config"), None);
    let root = dir.join("project");
    std::fs::create_dir_all(&root).expect("grep root");
    hub.set_active_context(Some(root.clone()), Vec::new());
    assert_eq!(hub.grep_root(), root);
    hub.set_active_context(None, Vec::new());
    assert_ne!(hub.grep_root(), root);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn quicklinks_and_frontmost_targets_are_forwarded() {
    let dir = TestTemp::new("spark-hub-ql");
    let hub = PluginHub::new(dir.join("config"), None);
    assert!(hub.quicklinks_file_path().ends_with("quicklinks.json"));
    let before = hub.list_quicklinks();
    assert!(before.len() >= 3);
    let created = hub
        .upsert_quicklink(
            None,
            "Docs".to_string(),
            "docs".to_string(),
            "https://docs.rs/{query}".to_string(),
        )
        .expect("create quicklink");
    assert_eq!(created.len(), before.len() + 1);
    let saved = created
        .iter()
        .find(|entry| entry.keyword == "docs")
        .expect("new quicklink");
    assert_eq!(hub.list_quicklinks().len(), before.len() + 1);
    let deleted = hub.delete_quicklink(&saved.id).expect("delete");
    assert_eq!(deleted.len(), before.len());
    assert!(deleted.iter().all(|entry| entry.id != saved.id));
    hub.set_frontmost_target(
        Some(42),
        Some("Safari".to_string()),
        Some("com.apple.Safari".to_string()),
    );
    let frontmost = hub.active_context_for_test();
    assert_eq!(frontmost.source_pid, Some(42));
    assert_eq!(frontmost.source_app, "Safari");
    assert_eq!(frontmost.source_bundle_id, "com.apple.Safari");
    hub.set_frontmost_target(None, None, None);
    let cleared = hub.active_context_for_test();
    assert_eq!(cleared.source_pid, None);
    assert!(cleared.source_app.is_empty());
    assert!(cleared.source_bundle_id.is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn active_context_and_snippet_lookup_are_forwarded() {
    let dir = TestTemp::new("spark-hub-context");
    let hub = PluginHub::new(dir.join("config"), None);
    let root = dir.join("project");
    let file = root.join("notes.txt");
    std::fs::create_dir_all(&root).expect("project");
    std::fs::write(&file, b"n").expect("file");
    hub.set_frontmost_target(
        Some(7),
        Some("Code".to_string()),
        Some("com.microsoft.VSCode".to_string()),
    );
    hub.set_active_context(Some(root.clone()), vec![file.clone()]);
    assert_eq!(hub.grep_root(), root);
    let active = hub.active_context_for_test();
    assert_eq!(active.active_dir, Some(root));
    assert_eq!(active.selected_files, vec![file]);
    assert_eq!(active.source_pid, Some(7));
    assert_eq!(active.source_app, "Code");
    assert_eq!(active.source_bundle_id, "com.microsoft.VSCode");
    let date = hub.get_snippet("date").expect("default date snippet");
    assert_eq!(date.body, "{date}");
    assert!(hub.get_snippet("missing-snippet").is_none());
    hub.set_active_context(None, Vec::new());
    let cleared = hub.active_context_for_test();
    assert_eq!(cleared.active_dir, None);
    assert!(cleared.selected_files.is_empty());
    assert_eq!(cleared.source_pid, Some(7));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn active_browser_context_and_vscode_imports_are_forwarded() {
    use spark_cap_browser::ActiveBrowserTab;

    let dir = TestTemp::new("spark-hub-browser");
    std::fs::create_dir_all(dir.path().join("config")).expect("temp config dir");
    let hub = PluginHub::new(dir.join("config"), None);
    let url = "https://example.com/spark-tab";
    hub.set_active_browser_context(
        Some("com.apple.Safari".to_string()),
        Some(ActiveBrowserTab {
            browser_id: "safari".to_string(),
            browser_name: "Safari".to_string(),
            bundle_id: "com.apple.Safari".to_string(),
            title: "Spark Tab".to_string(),
            url: url.to_string(),
        }),
    );
    let (bundle, tab) = hub.browser_context_for_test();
    assert_eq!(bundle.as_deref(), Some("com.apple.Safari"));
    assert_eq!(tab.expect("tab").url, url);
    hub.set_active_browser_context(None, None);
    assert!(hub.browser_context_for_test().1.is_none());

    let source = dir.join("vscode");
    std::fs::create_dir_all(source.join("lang")).expect("snippet dir");
    std::fs::write(
        source.join("lang").join("rust.json"),
        "{\n  \"Fn\": {\n    \"prefix\": \"fn\",\n    \"body\": \"fn ${1:name}() {\\n    $0\\n}\"\n  }\n}\n",
    )
    .expect("snippet file");
    let report = hub
        .import_vscode_snippets(&source)
        .expect("import snippets");
    assert_eq!(report.imported, 1);
    assert_eq!(report.updated, 0);
    let snippet = hub.get_snippet("vscode:rust:fn").expect("imported snippet");
    assert!(snippet.body.contains("${1:name}"));
    let _sources = hub.discover_vscode_snippet_sources();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn reload_from_disk_refreshes_core_builtins_and_browser_sources() {
    let dir = TestTemp::new("spark-hub-reload");
    let hub = PluginHub::new(dir.to_path_buf(), None);
    assert!(hub.is_core_enabled("clipboard"));
    assert!(
        hub.list_browser_sources()
            .iter()
            .any(|source| source.id == "edge" && source.enabled)
    );
    std::fs::write(
        dir.path().join("plugins_state.json"),
        r#"{"clipboard":false,"snippets":false}"#,
    )
    .expect("state");
    std::fs::write(dir.path().join("browser_sources.json"), r#"{"edge":false}"#).expect("browsers");
    let clipboard = std::sync::Arc::new(
        spark_core::ClipboardStore::open_in_memory().expect("memory clipboard"),
    );
    let engine = spark_core::SparkEngine::new(
        clipboard,
        std::sync::Arc::new(PluginHub::new(dir.to_path_buf(), None))
            as std::sync::Arc<dyn spark_core::AsyncPluginProvider>,
    );
    hub.reload_from_disk(&engine);
    assert!(!hub.is_core_enabled("clipboard"));
    assert!(!engine.is_core_plugin_enabled("clipboard"));
    assert!(
        hub.list_cards()
            .iter()
            .any(|card| card.id == "clipboard" && !card.enabled)
    );
    assert!(
        hub.list_browser_sources()
            .iter()
            .any(|source| source.id == "edge" && !source.enabled)
    );
}

#[test]
fn state_lock_recovers_from_poisoned_mutex() {
    let mutex = Mutex::new(42_u32);
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let mut guard = mutex.lock().expect("acquire");
        *guard = 99;
        panic!("intentional poison");
    }));
    assert!(mutex.is_poisoned());
    assert_eq!(*lock(&mutex), 99);
}

#[test]
fn state_io_rejects_oversized_and_symlink_files() {
    let dir = TestTemp::new("spark-hub-state-bounds");
    let state_path = dir.path().join("plugins_state.json");

    let file = std::fs::File::create(&state_path).expect("create oversized state");
    file.set_len(2 * 1024 * 1024).expect("grow state");
    assert!(state::read_state_map(&state_path).is_empty());
    std::fs::remove_file(&state_path).expect("remove oversized");

    let real = dir.path().join("real.json");
    std::fs::write(&real, br#"{"clipboard":false}"#).expect("write real");
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&real, &state_path).expect("symlink state");
        assert!(state::read_state_map(&state_path).is_empty());
        let err = persist_state_entry(&state_path, "clipboard", true)
            .expect_err("symlink state write must fail");
        assert!(err.to_string().contains("symlink"));
    }
}

#[test]
fn manifest_filename_validator_blocks_path_traversal() {
    assert!(surface_match::is_safe_manifest_filename("Cargo.toml"));
    assert!(!surface_match::is_safe_manifest_filename(""));
    assert!(!surface_match::is_safe_manifest_filename("."));
    assert!(!surface_match::is_safe_manifest_filename("../Cargo.toml"));
    assert!(!surface_match::is_safe_manifest_filename("sub/file.json"));
    assert!(!surface_match::is_safe_manifest_filename("sub\\file.json"));
    assert!(!surface_match::is_safe_manifest_filename("/etc/passwd"));
}
