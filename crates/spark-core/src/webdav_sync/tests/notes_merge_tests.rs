use std::collections::BTreeMap;

use super::super::*;
use super::mock::*;
use super::notes_sync_tests::spawn_stateful_webdav;
use crate::notes::NotesStore;

#[test]
fn three_way_merge_fast_forwards_clean_edits_dedups_conflicts_propagates_unpin_and_local_tombstones()
 {
    let server = spawn_stateful_webdav();
    let device_a = tempfile::tempdir().unwrap();
    let device_b = tempfile::tempdir().unwrap();
    let secrets_a = MemoryWebDavSecretStore::new();
    let secrets_b = MemoryWebDavSecretStore::new();

    std::fs::write(device_a.path().join("hotkey.json"), "{}\n").unwrap();
    let store_a = NotesStore::new(device_a.path());
    store_a
        .save_note("remote-ff.md", "# Remote FF\nv1\n")
        .unwrap();
    store_a
        .save_note("local-keep.md", "# Local Keep\nv1\n")
        .unwrap();
    store_a
        .save_note("converge.md", "# Converge\nv1\n")
        .unwrap();
    store_a
        .save_note("local-del.md", "# Local Del\nv1\n")
        .unwrap();
    assert!(store_a.toggle_pin("remote-ff.md").unwrap());

    config_for(&server, "spark/spark-config.json")
        .save_with_secrets(device_a.path(), &secrets_a)
        .unwrap();
    config_for(&server, "spark/spark-config.json")
        .save_with_secrets(device_b.path(), &secrets_b)
        .unwrap();

    push_and_record_with_secrets(device_a.path(), &secrets_a).unwrap();
    pull_and_record_with_secrets(device_b.path(), &secrets_b).unwrap();

    let store_b = NotesStore::new(device_b.path());
    assert!(store_b.get_note("remote-ff.md").unwrap().pinned);

    store_a
        .save_note("remote-ff.md", "# Remote FF\nv2 from A\n")
        .unwrap();
    assert!(!store_a.toggle_pin("remote-ff.md").unwrap());
    store_a
        .save_note("converge.md", "# Converge\nsame v2\n")
        .unwrap();
    push_and_record_with_secrets(device_a.path(), &secrets_a).unwrap();

    store_b
        .save_note("local-keep.md", "# Local Keep\nv2 on B\n")
        .unwrap();
    store_b
        .save_note("converge.md", "# Converge\nsame v2\n")
        .unwrap();
    store_b.delete_note("local-del.md").unwrap();

    let pull_b = pull_and_record_with_secrets(device_b.path(), &secrets_b).unwrap();
    assert_eq!(pull_b.conflict_count, 0, "{:?}", pull_b.conflict_files);
    let ff_doc = store_b.get_note("remote-ff.md").unwrap();
    assert_eq!(ff_doc.content, "# Remote FF\nv2 from A\n");
    assert!(!ff_doc.pinned, "LWW unpin from Device A must propagate");
    assert_eq!(
        store_b.get_note("local-keep.md").unwrap().content,
        "# Local Keep\nv2 on B\n"
    );
    assert_eq!(
        store_b.get_note("converge.md").unwrap().content,
        "# Converge\nsame v2\n"
    );
    assert!(
        !store_b.notes_dir().join("local-del.md").exists(),
        "local tombstone must prevent unchanged remote note from resurrecting"
    );

    // Repeated pulls of the same divergent remote revision must not create duplicate `.conflict-*` files.
    store_a
        .save_note("converge.md", "# Converge\ndivergent A\n")
        .unwrap();
    push_and_record_with_secrets(device_a.path(), &secrets_a).unwrap();
    store_b
        .save_note("converge.md", "# Converge\ndivergent B\n")
        .unwrap();
    let first_conflict = pull_and_record_with_secrets(device_b.path(), &secrets_b).unwrap();
    assert_eq!(first_conflict.conflict_count, 1);
    let second_conflict = pull_and_record_with_secrets(device_b.path(), &secrets_b).unwrap();
    assert_eq!(second_conflict.conflict_count, 0);
    assert_eq!(store_b.note_counts(), (3, 1));
}

#[test]
fn sync_notes_false_skips_both_push_upload_and_pull_modification_of_notes() {
    let server = spawn_stateful_webdav();
    let remote_seeder = tempfile::tempdir().unwrap();
    let local_dir = tempfile::tempdir().unwrap();
    let seeder_secrets = MemoryWebDavSecretStore::new();
    let local_secrets = MemoryWebDavSecretStore::new();

    std::fs::write(local_dir.path().join("hotkey.json"), "{\"v\":1}\n").unwrap();
    let local_store = NotesStore::new(local_dir.path());
    local_store
        .save_note("private-local.md", "# Local Only\nStay private\n")
        .unwrap();

    let mut local_cfg = config_for(&server, "spark/spark-config.json");
    local_cfg.sync_notes = false;
    local_cfg
        .save_with_secrets(local_dir.path(), &local_secrets)
        .unwrap();

    let pushed = push_and_record_with_secrets(local_dir.path(), &local_secrets).unwrap();
    assert_eq!(pushed.note_count, 0);
    let put_req = server
        .requests()
        .into_iter()
        .find(|req| req.method == "PUT")
        .expect("PUT sent");
    let uploaded: ConfigSnapshot = serde_json::from_slice(&put_req.body).unwrap();
    assert!(uploaded.notes.is_none());

    std::fs::write(remote_seeder.path().join("hotkey.json"), "{\"v\":2}\n").unwrap();
    NotesStore::new(remote_seeder.path())
        .save_note("remote-note.md", "# Remote Note\n")
        .unwrap();
    config_for(&server, "spark/spark-config.json")
        .save_with_secrets(remote_seeder.path(), &seeder_secrets)
        .unwrap();
    pull_and_record_with_secrets(remote_seeder.path(), &seeder_secrets).unwrap();
    push_and_record_with_secrets(remote_seeder.path(), &seeder_secrets).unwrap();

    let pulled = pull_and_record_with_secrets(local_dir.path(), &local_secrets).unwrap();
    assert_eq!(pulled.note_count, 0);
    assert!(!local_store.notes_dir().join("remote-note.md").exists());
    assert_eq!(
        local_store.get_note("private-local.md").unwrap().content,
        "# Local Only\nStay private\n"
    );
}

#[test]
fn apply_snapshot_rejects_malicious_remote_note_filenames_before_writing_to_disk() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("hotkey.json"), "{\"safe\":true}\n").unwrap();
    let store = NotesStore::new(dir.path());
    store.save_note("keep.md", "# Keep\n").unwrap();

    for bad_id in ["../pwned.md", "CON.md"] {
        let mut evil_notes = SyncedNotesBundle::default();
        evil_notes.files.insert(
            bad_id.to_string(),
            SyncedNoteEntry {
                content: "# Pwned\n".to_string(),
                sha256: crate::notes::sha256_hex(b"# Pwned\n"),
                modified_ms: 100,
                created_ms: 100,
            },
        );
        let mut snap = snapshot_with(BTreeMap::from([(
            "hotkey.json".to_string(),
            serde_json::json!({"safe": false}),
        )]));
        snap.notes = Some(evil_notes);

        assert!(apply_snapshot_to_local(dir.path(), &snap).is_err());
        assert!(!dir.path().parent().unwrap().join("pwned.md").exists());
        assert_eq!(
            std::fs::read_to_string(dir.path().join("hotkey.json")).unwrap(),
            "{\"safe\":true}\n"
        );
        assert_eq!(store.get_note("keep.md").unwrap().content, "# Keep\n");
    }
}
