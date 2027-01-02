use std::fs;

use super::super::*;

#[test]
fn crud_pin_rename_and_tombstone_lifecycle_persists_plain_markdown_atomically() {
    let dir = tempfile::tempdir().unwrap();
    let store = NotesStore::new(dir.path());

    let first = store
        .create_note(
            Some("Product Roadmap"),
            "Ship #sync and #ux/polish\n- [ ] Test",
        )
        .unwrap();
    assert_eq!(first.id, "product-roadmap.md");
    assert_eq!(first.title, "Product Roadmap");
    assert_eq!(
        first.tags,
        vec!["sync".to_string(), "ux/polish".to_string()]
    );
    assert!(!first.pinned);
    assert!(first.path.is_file());

    let second = store
        .create_note(Some("Product Roadmap"), "Second copy with #待办")
        .unwrap();
    assert_eq!(second.id, "product-roadmap-2.md");

    let cjk = store
        .create_note(Some("周报 2027"), "本周完成 #工作/同步 模块")
        .unwrap();
    assert_eq!(cjk.id, "周报-2027.md");
    assert_eq!(cjk.title, "周报 2027");

    let listed = store.list_notes(None, None).unwrap();
    assert_eq!(
        listed.iter().map(|n| n.id.as_str()).collect::<Vec<_>>(),
        vec!["周报-2027.md", "product-roadmap-2.md", "product-roadmap.md"]
    );

    // Pinning moves the oldest note to the top, and unpinning restores recency order.
    assert!(store.toggle_pin("product-roadmap.md").unwrap());
    let pinned_first = store.list_notes(None, None).unwrap();
    assert_eq!(pinned_first[0].id, "product-roadmap.md");
    assert!(pinned_first[0].pinned);

    assert!(!store.toggle_pin("product-roadmap.md").unwrap());
    let unpinned_order = store.list_notes(None, None).unwrap();
    assert_eq!(
        unpinned_order
            .iter()
            .map(|n| n.id.as_str())
            .collect::<Vec<_>>(),
        vec!["周报-2027.md", "product-roadmap-2.md", "product-roadmap.md"]
    );
    assert!(!unpinned_order[2].pinned);
    assert!(store.toggle_pin("product-roadmap.md").unwrap());

    // Auto-save updates content, preserves created_ms, is idempotent on identical content, and enforces 0600.
    let updated = store
        .save_note(
            "product-roadmap.md",
            "# Product Roadmap v2\n\n- [x] Done #sync\n- [ ] Next\n",
        )
        .unwrap();
    assert_eq!(updated.title, "Product Roadmap v2");
    assert_eq!(updated.created_ms, first.created_ms);
    assert!(updated.modified_ms > first.modified_ms);
    assert_eq!(updated.stats.completed_tasks, 1);
    assert_eq!(updated.stats.open_tasks, 1);
    assert_eq!(updated.stats.tasks_label().as_deref(), Some("1/2 tasks"));

    let noop_save = store
        .save_note(
            "product-roadmap.md",
            "# Product Roadmap v2\n\n- [x] Done #sync\n- [ ] Next\n",
        )
        .unwrap();
    assert_eq!(noop_save.modified_ms, updated.modified_ms);

    store
        .save_note(
            "product-roadmap.conflict-20270102-120000.md",
            "# Conflict copy\n",
        )
        .unwrap();
    assert_eq!(store.note_counts(), (3, 1));
    store
        .delete_note("product-roadmap.conflict-20270102-120000.md")
        .unwrap();

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        for path in [&updated.path, &store.meta_path()] {
            let mode = fs::metadata(path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600, "expected 0600 on {}", path.display());
        }
    }
    let lingering_tmp = fs::read_dir(store.notes_dir())
        .unwrap()
        .filter_map(Result::ok)
        .any(|entry| entry.file_name().to_string_lossy().contains("spark-tmp"));
    assert!(!lingering_tmp, "atomic save must not leave temp files");

    // Renaming transfers pin metadata, rejects collisions, and records a tombstone for old_id.
    let collision_err = store
        .rename_note("product-roadmap.md", "product-roadmap-2.md")
        .unwrap_err()
        .to_string();
    assert!(collision_err.contains("already exists"), "{collision_err}");

    let renamed = store
        .rename_note("product-roadmap.md", "roadmap-2027.md")
        .unwrap();
    assert_eq!(renamed.id, "roadmap-2027.md");
    assert!(renamed.pinned);
    assert!(!store.notes_dir().join("product-roadmap.md").exists());
    let meta_after_rename = store.load_meta().unwrap();
    assert!(
        meta_after_rename
            .tombstones
            .contains_key("product-roadmap.md")
    );

    // Deleting a note removes the file and records a soft-delete tombstone with its last SHA-256.
    let second_sha = store.get_note("product-roadmap-2.md").unwrap().sha256;
    store.delete_note("product-roadmap-2.md").unwrap();
    assert!(!store.notes_dir().join("product-roadmap-2.md").exists());
    let meta_after_delete = store.load_meta().unwrap();
    let stone = meta_after_delete
        .tombstones
        .get("product-roadmap-2.md")
        .expect("tombstone recorded");
    assert_eq!(stone.last_sha256.as_deref(), Some(second_sha.as_str()));
    assert_eq!(
        meta_after_delete
            .pins
            .get("product-roadmap-2.md")
            .map(|p| p.pinned),
        Some(false)
    );

    let missing_err = store
        .delete_note("product-roadmap-2.md")
        .unwrap_err()
        .to_string();
    assert!(missing_err.contains("not found"), "{missing_err}");
}

#[test]
fn daily_note_and_scratchpad_preserve_existing_content_and_append_cleanly() {
    let dir = tempfile::tempdir().unwrap();
    let store = NotesStore::new(dir.path());

    let daily = store.create_or_open_daily_note("2027-01-02").unwrap();
    assert_eq!(daily.id, "2027-01-02.md");
    assert_eq!(daily.title, "2027-01-02");
    assert_eq!(daily.content, "# 2027-01-02\n\n");

    store
        .save_note("2027-01-02.md", "# 2027-01-02\n\n- [ ] Morning review\n")
        .unwrap();
    let reopened = store.create_or_open_daily_note("2027-01-02").unwrap();
    assert_eq!(reopened.content, "# 2027-01-02\n\n- [ ] Morning review\n");

    let listed = store.list_notes(None, None).unwrap();
    assert!(listed[0].is_daily);

    let s1 = store
        .append_to_scratchpad("Quick idea about #webdav ETag", "2027-01-02 10:15")
        .unwrap();
    assert_eq!(s1.id, SCRATCHPAD_NOTE_ID);
    assert!(s1.content.starts_with("# Scratchpad\n"));
    assert!(
        s1.content
            .contains("## 2027-01-02 10:15\nQuick idea about #webdav ETag\n")
    );

    let s2 = store
        .append_to_scratchpad("Follow-up thought #待办", "2027-01-02 11:30")
        .unwrap();
    assert!(s2.content.contains("## 2027-01-02 10:15"));
    assert!(
        s2.content
            .contains("## 2027-01-02 11:30\nFollow-up thought #待办\n")
    );
    assert_eq!(s2.tags, vec!["webdav".to_string(), "待办".to_string()]);

    let s3 = store.append_to_scratchpad("Untimed note", "   ").unwrap();
    assert!(s3.content.ends_with("\n\nUntimed note\n"), "{}", s3.content);
}

#[test]
fn list_notes_supports_boundary_fuzzy_search_pinyin_and_nested_tag_filters() {
    let dir = tempfile::tempdir().unwrap();
    let store = NotesStore::new(dir.path());

    store
        .save_note(
            "scattered.md",
            "# Random Archive\n\nThe quick brown fox jumps over roadmap mentions in passing.\n",
        )
        .unwrap();
    store
        .save_note(
            "q1-plan.md",
            "# WebDAV Roadmap\n\n- [ ] ETag conflict guard #work/sync #rust\n",
        )
        .unwrap();
    store
        .save_note(
            "cjk-todo.md",
            "# 每日待办清单\n\n整理跨设备同步测试 #待办 #work/qa\n",
        )
        .unwrap();

    let roadmap_hits = store.list_notes(Some("roadmap"), None).unwrap();
    assert_eq!(roadmap_hits[0].id, "q1-plan.md");

    let acronym_hits = store.list_notes(Some("wr"), None).unwrap();
    assert_eq!(acronym_hits[0].id, "q1-plan.md");

    let cjk_hits = store.list_notes(Some("跨设备"), None).unwrap();
    assert_eq!(cjk_hits.len(), 1);
    assert_eq!(cjk_hits[0].id, "cjk-todo.md");

    let pinyin_hits = store.list_notes(Some("mrdb"), None).unwrap();
    assert_eq!(pinyin_hits.len(), 1);
    assert_eq!(pinyin_hits[0].id, "cjk-todo.md");

    let work_all = store.list_notes(None, Some("#work")).unwrap();
    assert_eq!(work_all.len(), 2);

    let work_sync = store.list_notes(None, Some("work/sync")).unwrap();
    assert_eq!(work_sync.len(), 1);
    assert_eq!(work_sync[0].id, "q1-plan.md");

    let combined = store
        .list_notes(Some("roadmap"), Some("#work/sync"))
        .unwrap();
    assert_eq!(combined.len(), 1);
    assert_eq!(combined[0].id, "q1-plan.md");
    assert!(
        store
            .list_notes(Some("roadmap"), Some("#work/qa"))
            .unwrap()
            .is_empty()
    );
}
