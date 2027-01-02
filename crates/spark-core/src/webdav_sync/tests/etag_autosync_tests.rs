use std::sync::{Arc, Mutex};

use super::super::*;
use super::mock::*;
use crate::notes::NotesStore;

#[derive(Clone)]
struct TaggedSnapshot {
    body: Vec<u8>,
    etag: String,
}

#[test]
fn etag_if_match_412_precondition_failed_pulls_merges_and_retries_without_clobbering() {
    let remote_state: Arc<Mutex<Option<TaggedSnapshot>>> = Arc::new(Mutex::new(None));
    let state_for_server = Arc::clone(&remote_state);
    let seen_412 = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let seen_412_server = Arc::clone(&seen_412);

    let server = MockServer::spawn(move |request| match request.method.as_str() {
        "MKCOL" => MockReply::status(201, "Created"),
        "PUT" => {
            let mut guard = state_for_server.lock().expect("mock state poisoned");
            if let Some(current) = guard.as_ref() {
                let Some(if_match) = header_value(request, "if-match") else {
                    return MockReply::status(428, "Precondition Required");
                };
                if if_match != current.etag {
                    seen_412_server.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    return MockReply::status(412, "Precondition Failed");
                }
            }
            let next_etag = match guard.as_ref().map(|item| item.etag.as_str()) {
                None => "\"etag-1\"".to_string(),
                Some("\"etag-1\"") => "\"etag-2\"".to_string(),
                _ => "\"etag-3\"".to_string(),
            };
            *guard = Some(TaggedSnapshot {
                body: request.body.clone(),
                etag: next_etag.clone(),
            });
            MockReply::status(200, "OK").with_header("ETag", &next_etag)
        }
        "GET" => {
            let guard = state_for_server.lock().expect("mock state poisoned");
            let current = guard.as_ref().expect("remote snapshot seeded");
            MockReply::status(200, "OK")
                .with_header("ETag", &current.etag)
                .with_body(current.body.clone())
        }
        _ => MockReply::status(500, "Unexpected method"),
    });

    let device_a = tempfile::tempdir().unwrap();
    let device_b = tempfile::tempdir().unwrap();
    let secrets_a = MemoryWebDavSecretStore::new();
    let secrets_b = MemoryWebDavSecretStore::new();

    std::fs::write(device_a.path().join("hotkey.json"), "{\"v\":1}\n").unwrap();
    let store_a = NotesStore::new(device_a.path());
    store_a
        .save_note("roadmap.md", "# Roadmap\nInitial\n")
        .unwrap();

    config_for(&server, "spark/spark-config.json")
        .save_with_secrets(device_a.path(), &secrets_a)
        .unwrap();
    config_for(&server, "spark/spark-config.json")
        .save_with_secrets(device_b.path(), &secrets_b)
        .unwrap();

    let first_push = push_and_record_with_secrets(device_a.path(), &secrets_a).unwrap();
    assert_eq!(first_push.etag.as_deref(), Some("\"etag-1\""));
    pull_and_record_with_secrets(device_b.path(), &secrets_b).unwrap();
    assert_eq!(
        WebDavSyncState::load_or_default(device_b.path())
            .last_etag
            .as_deref(),
        Some("\"etag-1\"")
    );

    store_a
        .save_note("roadmap.md", "# Roadmap\nRemote edit from A\n")
        .unwrap();
    store_a.save_note("from-a.md", "# From A\n").unwrap();
    let second_push = push_and_record_with_secrets(device_a.path(), &secrets_a).unwrap();
    assert_eq!(second_push.etag.as_deref(), Some("\"etag-2\""));

    let store_b = NotesStore::new(device_b.path());
    store_b
        .save_note("roadmap.md", "# Roadmap\nLocal edit from B\n")
        .unwrap();
    store_b.save_note("from-b.md", "# From B\n").unwrap();

    let recovered = push_and_record_with_secrets(device_b.path(), &secrets_b).unwrap();
    assert_eq!(seen_412.load(std::sync::atomic::Ordering::SeqCst), 1);
    assert_eq!(recovered.etag.as_deref(), Some("\"etag-3\""));
    assert_eq!(recovered.conflict_count, 1);
    assert_eq!(
        WebDavSyncState::load_or_default(device_b.path())
            .last_etag
            .as_deref(),
        Some("\"etag-3\"")
    );

    assert_eq!(store_b.get_note("from-a.md").unwrap().content, "# From A\n");
    assert_eq!(store_b.get_note("from-b.md").unwrap().content, "# From B\n");
    assert_eq!(
        store_b.get_note("roadmap.md").unwrap().content,
        "# Roadmap\nLocal edit from B\n"
    );
    assert_eq!(
        store_b
            .get_note(&recovered.conflict_files[0])
            .unwrap()
            .content,
        "# Roadmap\nRemote edit from A\n"
    );

    let put_if_matches: Vec<Option<String>> = server
        .requests()
        .into_iter()
        .filter(|req| req.method == "PUT")
        .map(|req| header_value(&req, "if-match"))
        .collect();
    assert_eq!(
        put_if_matches,
        vec![
            None,
            Some("\"etag-1\"".to_string()),
            Some("\"etag-1\"".to_string()),
            Some("\"etag-2\"".to_string()),
        ]
    );
    let final_remote = remote_state
        .lock()
        .expect("mock state poisoned")
        .clone()
        .expect("remote snapshot stored");
    assert_eq!(final_remote.etag, "\"etag-3\"");
    let remote_bundle: ConfigSnapshot = serde_json::from_slice(&final_remote.body).unwrap();
    let remote_notes = remote_bundle.notes.expect("remote notes uploaded");
    assert_eq!(remote_notes.files.len(), 4);
    assert!(remote_notes.files.contains_key("from-a.md"));
    assert!(remote_notes.files.contains_key("from-b.md"));
    assert!(remote_notes.files.contains_key("roadmap.md"));
    assert!(
        remote_notes
            .files
            .contains_key(&recovered.conflict_files[0])
    );
}

#[test]
fn double_412_during_conflict_recovery_aborts_cleanly_while_preserving_local_merge() {
    let remote_snapshot = ConfigSnapshot {
        schema_version: SCHEMA_VERSION,
        updated_at_ms: 1_700_000_000_500,
        device_name: "remote-mac".to_string(),
        files: std::collections::BTreeMap::new(),
        notes: Some(SyncedNotesBundle {
            files: std::collections::BTreeMap::from([(
                "from-remote.md".to_string(),
                SyncedNoteEntry {
                    content: "# Remote Survivor\n".to_string(),
                    sha256: crate::notes::sha256_hex(b"# Remote Survivor\n"),
                    modified_ms: 500,
                    created_ms: 500,
                },
            )]),
            meta: Default::default(),
        }),
    };
    let body = serde_json::to_vec(&remote_snapshot).unwrap();
    let put_calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let put_calls_srv = Arc::clone(&put_calls);
    let server = MockServer::spawn(move |req| match req.method.as_str() {
        "MKCOL" => MockReply::status(201, "Created"),
        "PUT" => {
            put_calls_srv.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            MockReply::status(412, "Precondition Failed")
        }
        "GET" => MockReply::status(200, "OK")
            .with_header("ETag", "\"etag-moving-target\"")
            .with_body(body.clone()),
        _ => MockReply::status(405, "Method Not Allowed"),
    });

    let dir = tempfile::tempdir().unwrap();
    let secrets = MemoryWebDavSecretStore::new();
    let store = NotesStore::new(dir.path());
    store.save_note("local.md", "# Local\n").unwrap();
    let mut cfg = config_for(&server, "spark/spark-config.json");
    cfg.last_etag = Some("\"etag-stale\"".to_string());
    cfg.save_with_secrets(dir.path(), &secrets).unwrap();

    let err = push_and_record_with_secrets(dir.path(), &secrets)
        .unwrap_err()
        .to_string();
    assert!(
        err.contains("HTTP 412") && err.contains("safely merged locally"),
        "{err}"
    );
    assert_eq!(put_calls.load(std::sync::atomic::Ordering::SeqCst), 2);
    assert_eq!(store.get_note("local.md").unwrap().content, "# Local\n");
    assert_eq!(
        store.get_note("from-remote.md").unwrap().content,
        "# Remote Survivor\n"
    );
}

#[test]
fn auto_sync_coordinator_debounces_rapid_edits_clamps_interval_and_backs_off_failures() {
    let mut idle = AutoSyncCoordinator::new(WebDavConfig::default());
    idle.mark_dirty_at(1_000);
    assert!(!idle.should_push(100_000));
    assert!(!idle.should_pull(100_000));

    let cfg = WebDavConfig {
        enabled: true,
        server_url: "https://dav.example.com/dav/".to_string(),
        auto_sync: true,
        sync_interval_secs: 10,
        last_sync_ms: Some(100_000),
        ..WebDavConfig::default()
    };
    assert_eq!(cfg.effective_sync_interval_secs(), 60);
    let mut coord = AutoSyncCoordinator::new(cfg);
    assert_eq!(coord.interval_ms(), 60_000);
    assert_eq!(coord.debounce_ms(), 15_000);

    assert!(!coord.should_pull(159_999));
    assert!(coord.should_pull(160_000));
    coord.record_pull_succeeded(160_000);
    assert!(!coord.should_pull(200_000));

    coord.mark_dirty_at(200_000);
    assert!(!coord.should_push(210_000));
    assert!(!coord.should_pull(300_000));

    coord.mark_dirty_at(210_000);
    assert!(!coord.should_push(224_999));
    assert!(coord.should_push(225_000));

    // Multi-step exponential backoff (30s -> 60s -> 120s) and reset on success.
    coord.update_config(WebDavConfig {
        sync_interval_secs: 300,
        ..coord.config().clone()
    });
    coord.record_sync_failed(225_000);
    assert!(!coord.should_push(254_999));
    assert!(coord.should_push(255_000));

    coord.record_sync_failed(255_000);
    assert!(!coord.should_push(314_999));
    assert!(coord.should_push(315_000));

    coord.record_sync_failed(315_000);
    assert!(!coord.should_push(434_999));
    assert!(coord.should_push(435_000));

    coord.record_push_succeeded(435_000);
    assert!(!coord.is_dirty());
    assert!(!coord.should_push(460_000));

    coord.mark_dirty_at(500_000);
    coord.record_sync_failed(515_000);
    assert!(!coord.should_push(544_999));
    assert!(coord.should_push(545_000));

    let mut upper = WebDavConfig {
        sync_interval_secs: 99_999,
        ..coord.config().clone()
    };
    assert_eq!(upper.effective_sync_interval_secs(), 3_600);
    upper.auto_sync = false;
    coord.update_config(upper);
    coord.mark_dirty_at(600_000);
    assert!(!coord.should_push(700_000));
}
