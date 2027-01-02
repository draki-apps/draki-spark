use std::fs;
use std::sync::Arc;
use std::thread;

use super::super::*;

#[test]
fn unicode_cjk_emoji_and_nfd_titles_resolve_slug_collisions_cleanly() {
    let dir = tempfile::tempdir().unwrap();
    let store = NotesStore::new(dir.path());

    // Accented uppercase + CJK + emoji mix normalizes to lowercase Unicode stem.
    let mixed = store
        .create_note(Some("🚀 Café & 東京 2027!"), "Launch checklist")
        .unwrap();
    assert_eq!(mixed.id, "café-東京-2027.md");
    assert_eq!(mixed.title, "🚀 Café & 東京 2027!");

    // Decomposed NFD accents (macOS clipboard/Finder) do not split words mid-stem.
    let nfd = store
        .create_note(Some("Cafe\u{0301}s e\u{0301}clair"), "Pastry notes")
        .unwrap();
    assert_eq!(nfd.id, "cafes-eclair.md");

    // Emoji-only titles fall back to `note-YYYYMMDD-HHMMSS.md` and disambiguate rapid collisions.
    let emoji_1 = store.create_note(Some("🚀✨🔥"), "First rocket").unwrap();
    let emoji_2 = store.create_note(Some("🌈🎉"), "Second party").unwrap();
    let emoji_3 = store.create_note(Some("💡"), "Third idea").unwrap();
    assert!(emoji_1.id.starts_with("note-"), "{}", emoji_1.id);
    assert_ne!(emoji_1.id, emoji_2.id);
    assert_ne!(emoji_2.id, emoji_3.id);
    assert_eq!(emoji_1.title, "🚀✨🔥");
    assert_eq!(emoji_2.title, "🌈🎉");
    assert_eq!(emoji_3.title, "💡");

    // Body-derived note creation strips completed checkbox lead (`- [x] `) cleanly.
    let task_seeded = store
        .create_note(None, "- [x] Buy single-origin coffee\n")
        .unwrap();
    assert_eq!(task_seeded.id, "buy-single-origin-coffee.md");
    assert_eq!(task_seeded.title, "Buy single-origin coffee");

    // Rapid identical CJK titles allocate `-2`, `-3`, `-4` deterministically.
    let c1 = store.create_note(Some("架构评审"), "v1").unwrap();
    let c2 = store.create_note(Some("架构评审"), "v2").unwrap();
    let c3 = store.create_note(Some("架构评审"), "v3").unwrap();
    assert_eq!(
        [c1.id.as_str(), c2.id.as_str(), c3.id.as_str()],
        ["架构评审.md", "架构评审-2.md", "架构评审-3.md"]
    );
}

#[test]
fn corrupt_or_truncated_meta_recovers_gracefully_and_self_heals_on_write() {
    let dir = tempfile::tempdir().unwrap();
    let store = NotesStore::new(dir.path());

    let note = store
        .create_note(Some("Resilient Note"), "Important #vault content")
        .unwrap();
    store.toggle_pin(&note.id).unwrap();

    for corrupt_payload in [
        b"" as &[u8],
        b"   \n",
        b"{\"schema_version\":1,\"pins\":{\"resilient-note.md\":",
        b"not-json-at-all",
        &[0xff, 0xfe, 0x00, 0x81],
    ] {
        fs::write(store.meta_path(), corrupt_payload).unwrap();
        let recovered_meta = store.load_meta().unwrap();
        assert_eq!(recovered_meta, NotesMeta::default());

        let listed = store.list_notes(None, None).unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].id, "resilient-note.md");
        assert_eq!(listed[0].title, "Resilient Note");
        assert_eq!(
            store.get_note("resilient-note.md").unwrap().content,
            note.content
        );
    }

    // Tampered traversal keys inside valid JSON are stripped during load sanitization.
    fs::write(
        store.meta_path(),
        r#"{
            "schema_version": 99,
            "pins": {
                "../escape.md": { "pinned": true, "updated_at_ms": 10 },
                "resilient-note.md": { "pinned": true, "updated_at_ms": 20 }
            },
            "tombstones": {
                "CON.md": { "id": "CON.md", "deleted_at_ms": 10 },
                "old.md": { "id": "mismatch.md", "deleted_at_ms": 30 }
            }
        }"#,
    )
    .unwrap();
    let sanitized = store.load_meta().unwrap();
    assert_eq!(sanitized.schema_version, NOTES_META_SCHEMA_VERSION);
    assert!(!sanitized.pins.contains_key("../escape.md"));
    assert!(sanitized.pins.contains_key("resilient-note.md"));
    assert!(!sanitized.tombstones.contains_key("CON.md"));
    assert_eq!(sanitized.tombstones["old.md"].id, "old.md");

    // Next write self-heals `.notes-meta.json` back into valid pretty JSON.
    fs::write(store.meta_path(), b"{truncated").unwrap();
    store
        .save_note("resilient-note.md", "# Resilient Note\n\nHealed write\n")
        .unwrap();
    let healed_raw = fs::read_to_string(store.meta_path()).unwrap();
    let healed_parsed: NotesMeta = serde_json::from_str(&healed_raw).unwrap();
    assert!(healed_parsed.revisions.contains_key("resilient-note.md"));
}

#[test]
fn rapid_consecutive_and_concurrent_saves_remain_atomic_monotonic_and_poison_tolerant() {
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(NotesStore::new(dir.path()));
    let created = store.create_note(Some("Rapid Stream"), "v0").unwrap();
    let initial_created_ms = created.created_ms;

    let mut prev_modified = created.modified_ms;
    for step in 1..=25 {
        let saved = store
            .save_note(
                &created.id,
                &format!("# Rapid Stream\n\nRevision {step} #perf\n"),
            )
            .unwrap();
        assert_eq!(saved.created_ms, initial_created_ms);
        assert!(
            saved.modified_ms > prev_modified,
            "step {step} must advance modified_ms monotonically"
        );
        prev_modified = saved.modified_ms;
    }

    // Poison the internal clock mutex directly and verify subsequent operations recover cleanly.
    let poisoned_store = Arc::clone(&store);
    let _ = thread::spawn(move || {
        let _guard = poisoned_store.guard.lock().unwrap();
        panic!("simulated thread panic while holding clock lock");
    })
    .join();
    assert!(store.guard.is_poisoned());

    let mut handles = Vec::new();
    for worker in 0..4 {
        let worker_store = Arc::clone(&store);
        let id = created.id.clone();
        handles.push(thread::spawn(move || {
            for turn in 0..8 {
                worker_store
                    .save_note(&id, &format!("# Rapid Stream\n\nWorker {worker}-{turn}\n"))
                    .unwrap();
            }
        }));
    }
    for handle in handles {
        handle.join().unwrap();
    }

    let final_doc = store.get_note(&created.id).unwrap();
    assert!(final_doc.content.starts_with("# Rapid Stream\n\nWorker "));
    assert_eq!(final_doc.created_ms, initial_created_ms);
    let lingering_tmp = fs::read_dir(store.notes_dir())
        .unwrap()
        .filter_map(Result::ok)
        .any(|entry| entry.file_name().to_string_lossy().contains("spark-tmp"));
    assert!(
        !lingering_tmp,
        "concurrent saves must leave zero temp files"
    );
}

#[cfg(unix)]
#[test]
fn rejects_symlinked_notes_directory_meta_and_skips_rogue_symlink_entries_in_list() {
    use std::os::unix::fs::symlink;

    let dir = tempfile::tempdir().unwrap();
    let real_outside_dir = dir.path().join("outside-dir");
    fs::create_dir_all(&real_outside_dir).unwrap();
    fs::write(real_outside_dir.join("secret.md"), "# Secret\n").unwrap();

    // 1. Symlinked `<config_dir>/notes` directory is rejected across every read/write API.
    let symlink_root = dir.path().join("symlink-config");
    fs::create_dir_all(&symlink_root).unwrap();
    symlink(&real_outside_dir, symlink_root.join(NOTES_DIR_NAME)).unwrap();

    let bad_dir_store = NotesStore::new(&symlink_root);
    assert_eq!(bad_dir_store.note_counts(), (0, 0));
    assert!(
        bad_dir_store
            .list_notes(None, None)
            .unwrap_err()
            .to_string()
            .contains("symlink")
    );
    assert!(
        bad_dir_store
            .get_note("secret.md")
            .unwrap_err()
            .to_string()
            .contains("symlink")
    );
    assert!(
        bad_dir_store
            .create_note(Some("Blocked"), "no")
            .unwrap_err()
            .to_string()
            .contains("symlink")
    );
    assert!(
        bad_dir_store
            .save_note("secret.md", "overwrite")
            .unwrap_err()
            .to_string()
            .contains("symlink")
    );
    assert!(
        bad_dir_store
            .delete_note("secret.md")
            .unwrap_err()
            .to_string()
            .contains("symlink")
    );
    assert_eq!(
        fs::read_to_string(real_outside_dir.join("secret.md")).unwrap(),
        "# Secret\n"
    );

    // 2. Inside a valid notes directory, a rogue symlinked `.md` file is skipped by `list_notes`
    // and `note_counts` without hiding valid notes, while direct `get_note`/`delete_note` reject it.
    let clean_root = dir.path().join("clean-config");
    let clean_store = NotesStore::new(&clean_root);
    clean_store
        .save_note("valid.md", "# Valid Note\n\nBody #safe\n")
        .unwrap();
    symlink(
        real_outside_dir.join("secret.md"),
        clean_store.notes_dir().join("rogue.md"),
    )
    .unwrap();

    assert_eq!(clean_store.note_counts(), (1, 0));
    let listed = clean_store.list_notes(None, None).unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].id, "valid.md");
    assert!(clean_store.get_note("rogue.md").is_err());
    assert!(clean_store.delete_note("rogue.md").is_err());
    assert!(clean_store.toggle_pin("rogue.md").is_err());

    // 3. Symlinked `.notes-meta.json` is rejected rather than treated as corrupt JSON.
    fs::remove_file(clean_store.meta_path()).unwrap();
    let outside_meta = dir.path().join("outside-meta.json");
    fs::write(&outside_meta, "{}").unwrap();
    symlink(&outside_meta, clean_store.meta_path()).unwrap();
    assert!(
        clean_store
            .load_meta()
            .unwrap_err()
            .to_string()
            .contains("symlink")
    );
}

#[test]
fn conflict_copy_detection_and_in_memory_filter_summaries_work_without_disk_rereads() {
    for raw in [
        "",
        ".conflict-20270102-100000.md",
        "con.v1.md",
        "roadmap.conflict-20270101-000000.md",
    ] {
        let c1 = format_conflict_filename(raw, 1_798_848_000_000, None);
        let c2 = format_conflict_filename(raw, 1_798_848_000_000, Some(2));
        validate_note_filename(&c1).unwrap();
        validate_note_filename(&c2).unwrap();
        assert!(is_conflict_note_filename(&c1));
        assert!(is_conflict_note_filename(&c2));
    }

    let dir = tempfile::tempdir().unwrap();
    let store = NotesStore::new(dir.path());
    store
        .save_note("alpha.md", "# Alpha Design\n\nShip #work/ui fast\n")
        .unwrap();
    store
        .save_note(
            "alpha.conflict-20270102-120000.md",
            "# Alpha Design (Remote)\n\nRemote #work/sync branch\n",
        )
        .unwrap();
    store
        .save_note("plain.md", "# Plain Scratch\n\nNo tags here\n")
        .unwrap();

    assert_eq!(store.note_counts(), (2, 1));
    let snapshot = store.list_notes(None, None).unwrap();
    assert_eq!(
        snapshot.iter().filter(|n| n.is_conflict).count(),
        1,
        "conflict copy must be flagged in summary"
    );

    // Remove the entire backing directory to prove `filter_note_summaries` performs zero disk I/O.
    fs::remove_dir_all(dir.path()).unwrap();

    let tagged_only = filter_note_summaries(&snapshot, Some("#"), None);
    assert_eq!(tagged_only.len(), 2);

    let nested_ui = filter_note_summaries(&snapshot, None, Some("#WORK/UI"));
    assert_eq!(nested_ui.len(), 1);
    assert_eq!(nested_ui[0].id, "alpha.md");

    let remote_hit = filter_note_summaries(&snapshot, Some("Remote"), Some("work"));
    assert_eq!(remote_hit.len(), 1);
    assert_eq!(remote_hit[0].id, "alpha.conflict-20270102-120000.md");
}
