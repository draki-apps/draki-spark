use std::collections::BTreeMap;

use super::super::*;
use crate::notes::NotesStore;
#[cfg(unix)]
use crate::notes::{NOTES_DIR_NAME, NOTES_META_FILE};

#[test]
fn conflict_naming_handles_multi_collisions_incoming_remote_and_long_cjk_stem_dedup() {
    let dir = tempfile::tempdir().unwrap();
    let store = NotesStore::new(dir.path());
    let long_id = format!("{}.md", "架构设计笔记".repeat(12)); // 216 UTF-8 bytes (> 180 cap)
    store.save_note(&long_id, "# Local Long\n").unwrap();
    store.save_note("shared.md", "# Local Shared\n").unwrap();
    // Pre-occupy the primary conflict slot on disk with an unrelated conflict revision.
    store
        .save_note(
            "shared.conflict-19700101-000001.md",
            "# Earlier Local Conflict\n",
        )
        .unwrap();

    let make_remote = |shared_body: &str, long_body: &str| {
        let mut bundle = SyncedNotesBundle::default();
        for (id, body) in [
            ("shared.md".to_string(), shared_body),
            // Also occupy `-2.md` in the incoming remote bundle so collision resolution steps to `-3.md`.
            (
                "shared.conflict-19700101-000001-2.md".to_string(),
                "# Remote Preexisting Conflict -2\n",
            ),
            (long_id.clone(), long_body),
        ] {
            bundle.files.insert(
                id,
                SyncedNoteEntry {
                    content: body.to_string(),
                    sha256: crate::notes::sha256_hex(body.as_bytes()),
                    modified_ms: 1_000,
                    created_ms: 1_000,
                },
            );
        }
        ConfigSnapshot {
            schema_version: SCHEMA_VERSION,
            updated_at_ms: 2_000,
            device_name: "peer".to_string(),
            files: BTreeMap::new(),
            notes: Some(bundle),
        }
    };

    let snap1 = make_remote("# Remote v1\n", "# Remote Long v1\n");
    apply_snapshot_to_local(dir.path(), &snap1).unwrap();
    assert_eq!(
        store
            .get_note("shared.conflict-19700101-000001-3.md")
            .unwrap()
            .content,
        "# Remote v1\n"
    );

    // Repeated pull of the same divergent remote revision creates zero duplicate conflict copies
    // (including for the >180-byte truncated CJK stem).
    let count_before = store.note_counts();
    apply_snapshot_to_local(dir.path(), &snap1).unwrap();
    assert_eq!(store.note_counts(), count_before);

    // Distinct remote revision at identical `modified_ms = 1_000` advances suffix cleanly to `-4.md`.
    let snap2 = make_remote("# Remote v2\n", "# Remote Long v1\n");
    apply_snapshot_to_local(dir.path(), &snap2).unwrap();
    assert_eq!(
        store
            .get_note("shared.conflict-19700101-000001-4.md")
            .unwrap()
            .content,
        "# Remote v2\n"
    );
}

#[cfg(unix)]
#[test]
fn symlink_refusal_prevents_partial_writes_across_configs_notes_backups_and_state() {
    use std::os::unix::fs::symlink;

    let dir = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    let outside_secret = outside.path().join("outside.json");
    std::fs::write(&outside_secret, "{\"untouched\":true}\n").unwrap();

    // Local `hotkey.json` is a symlink while incoming snapshot carries both notes and config:
    // `apply_snapshot_to_local` must abort BEFORE writing `notes/incoming.md` (zero partial writes).
    symlink(&outside_secret, dir.path().join("hotkey.json")).unwrap();
    let mut incoming_notes = SyncedNotesBundle::default();
    incoming_notes.files.insert(
        "incoming.md".to_string(),
        SyncedNoteEntry {
            content: "# Should Not Partially Write\n".to_string(),
            sha256: crate::notes::sha256_hex(b"# Should Not Partially Write\n"),
            modified_ms: 100,
            created_ms: 100,
        },
    );
    let snap = ConfigSnapshot {
        schema_version: SCHEMA_VERSION,
        updated_at_ms: 100,
        device_name: "remote".to_string(),
        files: BTreeMap::from([("hotkey.json".to_string(), serde_json::json!({"v": 2}))]),
        notes: Some(incoming_notes),
    };
    assert!(apply_snapshot_to_local(dir.path(), &snap).is_err());
    assert!(
        !dir.path().join(NOTES_DIR_NAME).join("incoming.md").exists(),
        "notes must not be partially written when a local config file is a symlink"
    );
    assert_eq!(
        std::fs::read_to_string(&outside_secret).unwrap(),
        "{\"untouched\":true}\n"
    );
    std::fs::remove_file(dir.path().join("hotkey.json")).unwrap();

    // Symlinked `notes` directory, `.notes-meta.json`, and dangling `.md` symlink are refused.
    symlink(outside.path(), dir.path().join(NOTES_DIR_NAME)).unwrap();
    assert!(collect_local_snapshot(dir.path()).is_err());
    assert!(apply_snapshot_to_local(dir.path(), &snap).is_err());
    std::fs::remove_file(dir.path().join(NOTES_DIR_NAME)).unwrap();

    std::fs::create_dir_all(dir.path().join(NOTES_DIR_NAME)).unwrap();
    symlink(
        &outside_secret,
        dir.path().join(NOTES_DIR_NAME).join(NOTES_META_FILE),
    )
    .unwrap();
    assert!(collect_local_snapshot(dir.path()).is_err());
    assert!(apply_snapshot_to_local(dir.path(), &snap).is_err());
    std::fs::remove_file(dir.path().join(NOTES_DIR_NAME).join(NOTES_META_FILE)).unwrap();

    symlink(
        dir.path().join("dangling-target"),
        dir.path().join(NOTES_DIR_NAME).join("dangling.md"),
    )
    .unwrap();
    assert!(collect_local_snapshot(dir.path()).is_err());
    assert!(apply_snapshot_to_local(dir.path(), &snap).is_err());
    std::fs::remove_file(dir.path().join(NOTES_DIR_NAME).join("dangling.md")).unwrap();

    // Symlinked `.webdav-backup`, `webdav.json`, and `webdav_state.json` are refused without overwrite.
    symlink(outside.path(), dir.path().join(".webdav-backup")).unwrap();
    assert!(apply_snapshot_to_local(dir.path(), &snap).is_err());
    std::fs::remove_file(dir.path().join(".webdav-backup")).unwrap();

    symlink(&outside_secret, dir.path().join(WEBDAV_CONFIG_FILE)).unwrap();
    assert!(WebDavConfig::default().save(dir.path()).is_err());
    std::fs::remove_file(dir.path().join(WEBDAV_CONFIG_FILE)).unwrap();

    symlink(&outside_secret, dir.path().join(WEBDAV_STATE_FILE)).unwrap();
    assert!(WebDavSyncState::default().save(dir.path()).is_err());
    assert_eq!(
        std::fs::read_to_string(&outside_secret).unwrap(),
        "{\"untouched\":true}\n"
    );
}

#[test]
fn coordinator_preserves_in_flight_edits_clamps_shrunk_backoff_and_resets_on_endpoint_repair() {
    let cfg = WebDavConfig {
        enabled: true,
        server_url: "https://broken.example.test/dav/".to_string(),
        auto_sync: true,
        sync_interval_secs: 600,
        ..WebDavConfig::default()
    };
    let mut coord = AutoSyncCoordinator::new(cfg.clone());
    coord.mark_dirty_at(10_000);

    // Push snapshot started at 25_000, user typed new edit at 26_500 while push was in flight.
    coord.mark_dirty_at(26_500);
    coord.record_push_succeeded(25_000);
    assert!(
        coord.is_dirty(),
        "newer in-flight edit must remain dirty after older push completes"
    );
    assert_eq!(coord.last_push_ms(), Some(25_000));
    assert!(!coord.should_pull(1_000_000));
    assert!(!coord.should_push(41_499));
    assert!(coord.should_push(41_500));

    // Backoff reaches 240s after 4 failures (30 -> 60 -> 120 -> 240), then interval shrinks to 60s.
    for t in [50_000, 80_000, 140_000, 260_000] {
        coord.record_sync_failed(t);
    }
    assert_eq!(coord.next_retry_after_ms(), Some(500_000));
    coord.update_config(WebDavConfig {
        sync_interval_secs: 60,
        ..cfg.clone()
    });
    assert_eq!(coord.next_retry_after_ms(), Some(320_000));

    // Fixing `server_url` immediately resets failure backoff.
    coord.update_config(WebDavConfig {
        server_url: "https://healthy.example.test/dav/".to_string(),
        ..cfg
    });
    assert_eq!(coord.consecutive_failures(), 0);
    assert_eq!(coord.next_retry_after_ms(), None);
    assert!(coord.should_push(270_000));
}
