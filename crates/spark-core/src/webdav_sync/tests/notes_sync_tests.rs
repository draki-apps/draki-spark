use std::sync::{Arc, Mutex};

use super::super::*;
use super::mock::*;
use crate::notes::{NoteTombstone, NotesStore, TOMBSTONE_RETENTION_MS};

struct StoredBlob {
    bytes: Vec<u8>,
    version: u64,
}

pub(super) fn spawn_stateful_webdav() -> MockServer {
    let state: Arc<Mutex<Option<StoredBlob>>> = Arc::new(Mutex::new(None));
    MockServer::spawn(move |request| match request.method.as_str() {
        "MKCOL" => MockReply::status(201, "Created"),
        "PUT" => {
            let mut guard = state.lock().expect("mock store mutex poisoned");
            let next_ver = guard.as_ref().map_or(1, |blob| blob.version + 1);
            let etag = format!("\"etag-v{next_ver}\"");
            if let Some(current) = guard.as_ref() {
                let current_etag = format!("\"etag-v{}\"", current.version);
                if let Some(if_match) = header_value(request, "if-match")
                    && if_match != current_etag
                {
                    return MockReply::status(412, "Precondition Failed");
                }
            }
            *guard = Some(StoredBlob {
                bytes: request.body.clone(),
                version: next_ver,
            });
            MockReply::status(200, "OK").with_header("ETag", &etag)
        }
        "GET" => {
            let guard = state.lock().expect("mock store mutex poisoned");
            match guard.as_ref() {
                Some(blob) => MockReply::status(200, "OK")
                    .with_header("ETag", &format!("\"etag-v{}\"", blob.version))
                    .with_body(blob.bytes.clone()),
                None => MockReply::status(404, "Not Found"),
            }
        }
        _ => MockReply::status(405, "Method Not Allowed"),
    })
}

#[test]
fn notes_push_pull_round_trip_syncs_markdown_pins_and_keeps_passwords_off_disk() {
    let server = spawn_stateful_webdav();
    let device_a = tempfile::tempdir().unwrap();
    let device_b = tempfile::tempdir().unwrap();
    let secrets_a = MemoryWebDavSecretStore::new();
    let secrets_b = MemoryWebDavSecretStore::new();

    std::fs::write(device_a.path().join("hotkey.json"), "{}\n").unwrap();
    let notes_a = NotesStore::new(device_a.path());
    notes_a
        .save_note("daily.md", "# Daily\n\n- [ ] Ship WebDAV #sync\n")
        .unwrap();
    notes_a
        .save_note("ideas.md", "# 灵感速记\n\n跨设备同步 #待办\n")
        .unwrap();
    assert!(notes_a.toggle_pin("ideas.md").unwrap());

    config_for(&server, "spark/spark-config.json")
        .save_with_secrets(device_a.path(), &secrets_a)
        .unwrap();
    config_for(&server, "spark/spark-config.json")
        .save_with_secrets(device_b.path(), &secrets_b)
        .unwrap();

    let pushed = push_and_record_with_secrets(device_a.path(), &secrets_a).unwrap();
    assert_eq!(pushed.note_count, 2);
    assert_eq!(pushed.conflict_count, 0);
    assert!(pushed.message.contains("2 notes"), "{}", pushed.message);

    let pulled = pull_and_record_with_secrets(device_b.path(), &secrets_b).unwrap();
    assert_eq!(pulled.note_count, 2);
    assert_eq!(pulled.conflict_count, 0);

    let notes_b = NotesStore::new(device_b.path());
    let listed = notes_b.list_notes(None, None).unwrap();
    assert_eq!(listed.len(), 2);
    assert_eq!(listed[0].id, "ideas.md");
    assert!(listed[0].pinned);
    assert_eq!(
        notes_b.get_note("daily.md").unwrap().content,
        "# Daily\n\n- [ ] Ship WebDAV #sync\n"
    );

    // Zero plaintext password on disk across webdav.json, webdav_state.json, and .notes-meta.json.
    for path in [
        device_a.path().join(WEBDAV_CONFIG_FILE),
        device_a.path().join(WEBDAV_STATE_FILE),
        notes_a.meta_path(),
        device_b.path().join(WEBDAV_CONFIG_FILE),
        device_b.path().join(WEBDAV_STATE_FILE),
        notes_b.meta_path(),
    ] {
        let raw = std::fs::read_to_string(&path).unwrap();
        assert!(
            !raw.contains(PASSWORD),
            "leaked password in {}",
            path.display()
        );
    }
}

#[test]
fn simultaneous_divergent_edits_preserve_both_versions_with_conflict_copy() {
    let server = spawn_stateful_webdav();
    let device_a = tempfile::tempdir().unwrap();
    let device_b = tempfile::tempdir().unwrap();
    let secrets_a = MemoryWebDavSecretStore::new();
    let secrets_b = MemoryWebDavSecretStore::new();

    std::fs::write(device_a.path().join("hotkey.json"), "{}\n").unwrap();
    let store_a = NotesStore::new(device_a.path());
    store_a
        .save_note("shared.md", "# Shared\nBase v1\n")
        .unwrap();

    config_for(&server, "spark/spark-config.json")
        .save_with_secrets(device_a.path(), &secrets_a)
        .unwrap();
    config_for(&server, "spark/spark-config.json")
        .save_with_secrets(device_b.path(), &secrets_b)
        .unwrap();

    // Establish shared base v1 on both Device A and Device B.
    push_and_record_with_secrets(device_a.path(), &secrets_a).unwrap();
    pull_and_record_with_secrets(device_b.path(), &secrets_b).unwrap();

    // Both devices independently modify `shared.md` with different SHA-256 content.
    store_a
        .save_note("shared.md", "# Shared\nEdited on Device A\n")
        .unwrap();
    let store_b = NotesStore::new(device_b.path());
    store_b
        .save_note("shared.md", "# Shared\nEdited on Device B\n")
        .unwrap();

    push_and_record_with_secrets(device_a.path(), &secrets_a).unwrap();
    let pull_b = pull_and_record_with_secrets(device_b.path(), &secrets_b).unwrap();

    assert_eq!(pull_b.conflict_count, 1);
    assert_eq!(pull_b.conflict_files.len(), 1);
    let conflict_name = &pull_b.conflict_files[0];
    assert!(
        conflict_name.starts_with("shared.conflict-") && conflict_name.ends_with(".md"),
        "unexpected conflict filename `{conflict_name}`"
    );

    // Device B keeps its own writing in `shared.md` AND preserves Device A's writing in conflict copy.
    assert_eq!(
        store_b.get_note("shared.md").unwrap().content,
        "# Shared\nEdited on Device B\n"
    );
    assert_eq!(
        store_b.get_note(conflict_name).unwrap().content,
        "# Shared\nEdited on Device A\n"
    );
}

#[test]
fn tombstones_propagate_deletions_unless_edited_after_delete_and_prune_after_30_days() {
    let server = spawn_stateful_webdav();
    let device_a = tempfile::tempdir().unwrap();
    let device_b = tempfile::tempdir().unwrap();
    let secrets_a = MemoryWebDavSecretStore::new();
    let secrets_b = MemoryWebDavSecretStore::new();

    std::fs::write(device_a.path().join("hotkey.json"), "{}\n").unwrap();
    let store_a = NotesStore::new(device_a.path());
    store_a
        .save_note("obsolete.md", "# Obsolete\nOld text\n")
        .unwrap();
    store_a
        .save_note("active.md", "# Active\nBase text\n")
        .unwrap();

    config_for(&server, "spark/spark-config.json")
        .save_with_secrets(device_a.path(), &secrets_a)
        .unwrap();
    config_for(&server, "spark/spark-config.json")
        .save_with_secrets(device_b.path(), &secrets_b)
        .unwrap();

    push_and_record_with_secrets(device_a.path(), &secrets_a).unwrap();
    pull_and_record_with_secrets(device_b.path(), &secrets_b).unwrap();

    // Device A deletes both notes and injects a >30-day expired tombstone to verify pruning.
    store_a.delete_note("obsolete.md").unwrap();
    store_a.delete_note("active.md").unwrap();
    let mut meta_a = store_a.load_meta().unwrap();
    meta_a.tombstones.insert(
        "ancient.md".to_string(),
        NoteTombstone {
            id: "ancient.md".to_string(),
            deleted_at_ms: crate::notes::unix_now_ms() - TOMBSTONE_RETENTION_MS - 60_000,
            last_sha256: None,
        },
    );
    store_a.save_meta_unlocked(&meta_a).unwrap();
    let delete_ts = store_a
        .load_meta()
        .unwrap()
        .tombstones
        .get("active.md")
        .unwrap()
        .deleted_at_ms;

    // Device B edits `active.md` AFTER Device A's tombstone timestamp, leaving `obsolete.md` untouched.
    let store_b = NotesStore::new(device_b.path());
    store_b
        .save_note("active.md", "# Active\nFresh post-delete writing on B\n")
        .unwrap();
    let mut meta_b = store_b.load_meta().unwrap();
    if let Some(rev) = meta_b.revisions.get_mut("active.md") {
        rev.modified_ms = rev.modified_ms.max(delete_ts + 1_000);
    }
    store_b.save_meta_unlocked(&meta_b).unwrap();

    push_and_record_with_secrets(device_a.path(), &secrets_a).unwrap();
    pull_and_record_with_secrets(device_b.path(), &secrets_b).unwrap();

    // `obsolete.md` was deleted cleanly on Device B; `active.md` survived because B edited it post-delete!
    assert!(!store_b.notes_dir().join("obsolete.md").exists());
    assert_eq!(
        store_b.get_note("active.md").unwrap().content,
        "# Active\nFresh post-delete writing on B\n"
    );
    let final_meta_b = store_b.load_meta().unwrap();
    assert!(!final_meta_b.tombstones.contains_key("ancient.md"));
    assert!(!final_meta_b.tombstones.contains_key("active.md"));
    assert!(final_meta_b.tombstones.contains_key("obsolete.md"));
}
