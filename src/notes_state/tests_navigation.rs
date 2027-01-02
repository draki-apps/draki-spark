use spark_core::notes::NOTES_DIR_NAME;

use super::super::State;
use crate::runtime_bridge::{self as rb, NotesOpenTarget};

struct NotesNavCleanup {
    config_dir: std::path::PathBuf,
    prev_visible: bool,
    prev_always_on_top: bool,
    prev_settings_tab: String,
    _clipboard: rb::HermeticClipboardGuard,
}

impl NotesNavCleanup {
    fn new() -> Self {
        let config_dir = rb::active_notes_config_dir();
        rb::reset_notes_sync_runtime_for_test();
        let _ = std::fs::remove_dir_all(config_dir.join(NOTES_DIR_NAME));
        let _ = std::fs::remove_file(config_dir.join("preferences.json"));
        let _ = rb::save_locale_pref("en");
        let _ = rb::clear_webdav_config();
        let _ = rb::take_notes_open_target();
        let prev_visible = rb::launcher_is_visible();
        let prev_always_on_top = rb::notes_always_on_top();
        let prev_settings_tab = rb::current_settings_tab();
        rb::set_notes_always_on_top(true);
        rb::save_settings_tab("general");
        Self {
            config_dir,
            prev_visible,
            prev_always_on_top,
            prev_settings_tab,
            _clipboard: rb::HermeticClipboardGuard::install(),
        }
    }
}

impl Drop for NotesNavCleanup {
    fn drop(&mut self) {
        rb::reset_notes_sync_runtime_for_test();
        let _ = rb::take_notes_open_target();
        rb::set_notes_always_on_top(self.prev_always_on_top);
        rb::save_settings_tab(&self.prev_settings_tab);
        let _ = std::fs::remove_dir_all(self.config_dir.join(NOTES_DIR_NAME));
        let _ = std::fs::remove_file(self.config_dir.join("preferences.json"));
        let _ = rb::clear_webdav_config();
        if self.prev_visible {
            rb::show_launcher();
        } else {
            rb::hide_launcher();
        }
        spark_core::set_display_locale("en");
    }
}

#[test]
fn keyboard_note_navigation_wraps_pinned_and_recent_flushes_dirty_draft_and_handles_filters() {
    let _guard = rb::launcher_test_guard();
    let _cleanup = NotesNavCleanup::new();

    let mut state = State::default();
    state.load_notes();
    // Empty vault navigation is a safe no-op.
    state.select_next_note();
    state.select_prev_note();
    assert!(state.active_note_id.is_empty());

    let store = rb::active_notes_store();
    store
        .save_note("one.md", "# One\n\nOldest pinned #core\n")
        .unwrap();
    store
        .save_note("two.md", "# Two\n\nMiddle recent #ops\n")
        .unwrap();
    store
        .save_note("three.md", "# Three\n\nNewest recent #ops\n")
        .unwrap();
    store.toggle_pin("one.md").unwrap();

    rb::stage_notes_open_target(NotesOpenTarget::NoteId("one.md".to_string()));
    state.load_notes();
    // Visual top-to-bottom order: [pinned: one.md] -> [recent: three.md, two.md]
    assert_eq!(state.active_note_id, "one.md");

    // Edit `one.md` without waiting 300ms, then press Cmd+J / ArrowDown (`select_next_note`):
    // dirty draft must flush synchronously before loading `three.md`.
    drop(state.on_editor_change("# One\n\nFlushed via Cmd+J #core\n".to_string()));
    assert!(state.editor_dirty);
    assert_eq!(state.save_status, "saving");

    state.select_next_note();
    assert_eq!(state.active_note_id, "three.md");
    assert!(!state.editor_dirty);
    assert_eq!(state.save_status, "saved");
    assert!(
        store
            .get_note("one.md")
            .unwrap()
            .content
            .contains("Flushed via Cmd+J")
    );

    state.select_next_note();
    assert_eq!(state.active_note_id, "two.md");

    // Wrap around from last recent row back to first pinned row.
    state.select_next_note();
    assert_eq!(state.active_note_id, "one.md");

    // Reverse wrap around from first pinned row to last recent row (`Cmd+K` / ArrowUp).
    state.select_prev_note();
    assert_eq!(state.active_note_id, "two.md");
    state.select_prev_note();
    assert_eq!(state.active_note_id, "three.md");

    // Filtering out the active note (`one.md`) then stepping selects the first/last filtered row.
    state.select_note("one.md".to_string());
    state.toggle_tag_filter("#ops".to_string());
    assert_eq!(state.filtered_notes_count, 2);
    state.select_next_note();
    assert_eq!(state.active_note_id, "three.md");

    state.select_note("one.md".to_string());
    state.select_prev_note();
    assert_eq!(state.active_note_id, "two.md");
}

#[test]
fn dirty_error_recovery_manual_save_now_and_delete_timer_cancellation_preserve_integrity() {
    let _guard = rb::launcher_test_guard();
    let _cleanup = NotesNavCleanup::new();

    let store = rb::active_notes_store();
    store
        .save_note("draft.md", "# Draft\n\nBaseline\n")
        .unwrap();

    let mut state = State::default();
    state.load_notes();
    assert_eq!(state.active_note_id, "draft.md");

    drop(state.on_editor_change("# Draft\n\nUnsaved important paragraph\n".to_string()));
    let save_gen = state.save_generation;

    // Simulate a transient background disk error: `editor_dirty` stays true so background
    // sync/config notifications do NOT clobber the unsaved buffer, and `save_now` retries & saves.
    state.apply_save_outcome(rb::NotesSaveOutcome {
        generation: save_gen,
        stale: false,
        ok: false,
        note_id: "draft.md".to_string(),
        modified_ms: 0,
        error: "transient busy".to_string(),
        sync: rb::NotesSyncSnapshot::default(),
    });
    assert_eq!(state.save_status, "error");
    assert!(state.editor_dirty);

    state.on_config_changed();
    state.on_sync_changed();
    assert!(
        state.editor_content.contains("Unsaved important paragraph"),
        "sync/config event must never overwrite an unsaved dirty editor buffer"
    );

    // CmdOrCtrl+S (`save_now`) flushes the dirty buffer synchronously.
    state.save_now();
    assert!(!state.editor_dirty);
    assert_eq!(state.save_status, "saved");
    assert!(
        store
            .get_note("draft.md")
            .unwrap()
            .content
            .contains("Unsaved important paragraph")
    );

    // Editing and immediately confirming delete cancels the in-flight debounced timer so the
    // deleted note is not resurrected.
    drop(state.on_editor_change("# Draft\n\nEdit right before delete\n".to_string()));
    assert_eq!(state.save_status, "saving");
    state.request_delete();
    state.confirm_delete();
    assert!(!store.notes_dir().join("draft.md").exists());
    assert!(state.active_note_id.is_empty());
}

#[test]
fn checklist_toggles_preserve_exact_byte_offsets_and_block_keys_while_live_cache_filters_without_disk_io()
 {
    let _guard = rb::launcher_test_guard();
    let cleanup = NotesNavCleanup::new();

    let store = rb::active_notes_store();
    let initial = "# Sprint\n\nIntro paragraph\n- [ ] Task A\n  * [X] Task B\nOutro line\n";
    store.save_note("sprint.md", initial).unwrap();
    store
        .save_note(
            "sprint.conflict-20270102-160000.md",
            "# Sprint (Conflict)\n\nRemote edit #conflict_tag\n",
        )
        .unwrap();

    let mut state = State::default();
    rb::stage_notes_open_target(NotesOpenTarget::NoteId("sprint.md".to_string()));
    state.load_notes();
    state.set_view_mode("split".to_string());

    let keys_before: Vec<String> = state.preview_blocks.iter().map(|b| b.key.clone()).collect();
    let bytes_before = state.editor_content.len();
    let chars_before = state.char_count;

    state.toggle_checklist_line(3);
    assert_eq!(state.editor_content.len(), bytes_before);
    assert_eq!(state.char_count, chars_before);
    assert_eq!(state.view_mode, "split");
    assert_eq!(
        state
            .preview_blocks
            .iter()
            .map(|b| b.key.clone())
            .collect::<Vec<_>>(),
        keys_before,
        "preview block keys must remain identical so scroll position never resets"
    );

    state.toggle_checklist_line(4);
    assert_eq!(state.editor_content.len(), bytes_before);
    assert_eq!(state.completed_tasks, 1);
    assert_eq!(state.total_tasks, 2);

    // Live edit adds `#fresh_tag`: tag pills and instant search update immediately in memory
    // even before the 300ms disk write fires, and search/tag filtering performs zero disk reads.
    drop(state.on_editor_change(
        "# Sprint\n\nIntro paragraph #fresh_tag\n- [x] Task A\n  * [ ] Task B\n".to_string(),
    ));
    assert!(
        state.tag_pills.iter().any(|p| p.tag == "fresh_tag"),
        "live typing must update tag pills immediately in memory"
    );

    // Remove the on-disk notes folder temporarily to prove search & tag filters do zero disk I/O.
    let backup_dir = cleanup.config_dir.join("notes_moved_check");
    std::fs::rename(store.notes_dir(), &backup_dir).unwrap();

    state.toggle_tag_filter("fresh_tag".to_string());
    assert_eq!(state.filtered_notes_count, 1);
    assert_eq!(state.recent_notes[0].id, "sprint.md");

    state.set_search_query("Conflict".to_string());
    assert_eq!(state.filtered_notes_count, 0);

    std::fs::rename(&backup_dir, store.notes_dir()).unwrap();

    // Clicking the conflict indicator clears blocking filters, flushes dirty draft, and focuses
    // the conflict note.
    state.focus_first_conflict();
    assert_eq!(state.active_note_id, "sprint.conflict-20270102-160000.md");
    assert!(state.active_note_conflict);
    assert!(state.search_query.is_empty());
    assert!(state.active_tag.is_empty());
}
