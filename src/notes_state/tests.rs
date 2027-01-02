use spark_core::notes::{NOTES_DIR_NAME, SCRATCHPAD_NOTE_ID};

use super::super::State;
use super::editor::apply_title_heading;
use super::preview::{format_relative_time, parse_preview_blocks};
use crate::runtime_bridge as rb;

struct NotesStateCleanup {
    config_dir: std::path::PathBuf,
    prev_visible: bool,
    prev_always_on_top: bool,
    prev_settings_tab: String,
    _clipboard: rb::HermeticClipboardGuard,
}

impl NotesStateCleanup {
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

impl Drop for NotesStateCleanup {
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
fn note_crud_daily_note_idempotency_and_safe_delete_confirmation() {
    let _guard = rb::launcher_test_guard();
    let _cleanup = NotesStateCleanup::new();

    let mut state = State::default();
    state.load_notes();
    assert_eq!(state.total_notes_count, 0);
    assert!(state.active_note_id.is_empty());
    state.request_delete();
    assert!(!state.confirming_delete);
    state.confirm_delete();
    assert!(state.status_toast.is_empty());

    // 1. Create note (CmdOrCtrl+N) populates editor & sidebar immediately.
    state.create_note();
    assert_eq!(state.total_notes_count, 1);
    assert_eq!(state.active_note_id, "untitled-note.md");
    assert_eq!(state.editor_title, "Untitled Note");
    assert_eq!(state.recent_notes.len(), 1);
    assert_eq!(state.save_status, "saved");

    // 2. Daily Note (CmdOrCtrl+D) is idempotent: second call reopens existing content untouched.
    state.open_daily_note_for_date("2027-01-02");
    assert_eq!(state.active_note_id, "2027-01-02.md");
    assert!(state.active_note_daily);
    assert_eq!(state.total_notes_count, 2);

    drop(state.on_editor_change("# 2027-01-02\n\n- [ ] Standup review #daily\n".to_string()));
    state.flush_dirty_draft();
    state.select_note("untitled-note.md".to_string());
    assert_eq!(state.active_note_id, "untitled-note.md");

    state.open_daily_note_for_date("2027-01-02");
    assert_eq!(state.active_note_id, "2027-01-02.md");
    assert!(state.editor_content.contains("Standup review #daily"));
    assert_eq!(
        state.total_notes_count, 2,
        "reopening today's daily note must not duplicate files"
    );

    // 3. Scratchpad quick action initializes scratchpad.md once and preserves edits on reopen.
    state.open_scratchpad();
    assert_eq!(state.active_note_id, SCRATCHPAD_NOTE_ID);
    assert_eq!(state.total_notes_count, 3);
    drop(state.on_editor_change("# Scratchpad\n\nKeep quick thought\n".to_string()));
    state.select_note("untitled-note.md".to_string());
    state.open_scratchpad();
    assert_eq!(state.active_note_id, SCRATCHPAD_NOTE_ID);
    assert!(state.editor_content.contains("Keep quick thought"));
    assert_eq!(state.total_notes_count, 3);

    // 4. Safe 2-step delete confirmation: Escape cancels dialog without deleting or closing.
    state.request_delete();
    assert!(state.confirming_delete);
    state.handle_escape();
    assert!(!state.confirming_delete);
    assert!(
        rb::active_notes_store()
            .get_note(SCRATCHPAD_NOTE_ID)
            .is_ok()
    );

    state.request_delete();
    state.confirm_delete();
    assert!(!state.confirming_delete);
    assert_eq!(state.total_notes_count, 2);
    let missing_err = rb::active_notes_store()
        .get_note(SCRATCHPAD_NOTE_ID)
        .expect_err("deleted scratchpad must not load");
    assert!(missing_err.to_string().contains("was not found"));
    assert!(
        !rb::active_notes_store()
            .notes_dir()
            .join(SCRATCHPAD_NOTE_ID)
            .exists()
    );
    assert!(
        rb::active_notes_store()
            .load_meta()
            .unwrap()
            .tombstones
            .contains_key(SCRATCHPAD_NOTE_ID),
        "deleted note must record WebDAV tombstone"
    );
}

#[test]
fn interactive_checklist_toggles_persist_to_disk_and_ignore_fenced_code_blocks() {
    let _guard = rb::launcher_test_guard();
    let _cleanup = NotesStateCleanup::new();

    let store = rb::active_notes_store();
    let md = "\
# Release Checklist

- [ ] Run codegen
  * [x] Check clippy
```md
- [ ] Example inside fence
```
- [ ] Verify unit tests
";
    store.save_note("release.md", md).unwrap();

    let blocks = parse_preview_blocks(md);
    let task_lines: Vec<(usize, bool, usize, &str)> = blocks
        .iter()
        .filter(|b| b.is_task)
        .map(|b| (b.line_index, b.checked, b.indent_level, b.text.as_str()))
        .collect();
    assert_eq!(
        task_lines,
        vec![
            (2, false, 0, "Run codegen"),
            (3, true, 1, "Check clippy"),
            (7, false, 0, "Verify unit tests"),
        ],
        "code-fenced checkbox must stay inside markdown chunk and not become clickable task"
    );

    let mut state = State::default();
    state.load_notes();
    assert_eq!(state.active_note_id, "release.md");
    assert_eq!(state.completed_tasks, 1);
    assert_eq!(state.total_tasks, 3);

    state.toggle_checklist_line(2);
    assert_eq!(state.completed_tasks, 2);
    assert_eq!(state.total_tasks, 3);
    assert_eq!(state.recent_notes[0].tasks_badge, "2/3");

    let on_disk = store.get_note("release.md").unwrap().content;
    assert!(on_disk.contains("- [x] Run codegen"));
    assert!(on_disk.contains("```md\n- [ ] Example inside fence\n```"));

    state.toggle_checklist_line(3);
    assert_eq!(state.completed_tasks, 1);
    assert_eq!(state.total_tasks, 3);
    assert!(
        store
            .get_note("release.md")
            .unwrap()
            .content
            .contains("  * [ ] Check clippy")
    );

    let before = store.get_note("release.md").unwrap().content;
    for non_task_line in [0, 5, 99] {
        state.toggle_checklist_line(non_task_line);
    }
    assert_eq!(state.completed_tasks, 1);
    assert_eq!(store.get_note("release.md").unwrap().content, before);
}

#[test]
fn pin_ordering_tag_pills_search_filter_and_conflict_badges_work_together() {
    let _guard = rb::launcher_test_guard();
    let _cleanup = NotesStateCleanup::new();

    let store = rb::active_notes_store();
    store
        .save_note("alpha.md", "# Alpha Specs\nCore #work #rust architecture\n")
        .unwrap();
    store
        .save_note("beta.md", "# Beta Ideas\nWeekend #personal notes\n")
        .unwrap();
    store
        .save_note(
            "alpha.conflict-20270102-150000.md",
            "# Alpha Specs (Laptop)\nConcurrent #work edit\n",
        )
        .unwrap();

    let mut state = State::default();
    state.load_notes();
    assert_eq!(state.total_notes_count, 3);
    assert_eq!(state.conflict_notes_count, 1);
    assert!(state.pinned_notes.is_empty());
    assert_eq!(state.recent_notes.len(), 3);

    let pill_summary: Vec<(&str, usize)> = state
        .tag_pills
        .iter()
        .map(|p| (p.tag.as_str(), p.count))
        .collect();
    assert_eq!(
        pill_summary,
        vec![("work", 2), ("personal", 1), ("rust", 1)]
    );

    state.select_note("alpha.md".to_string());
    state.toggle_pin_active();
    assert!(state.active_note_pinned);
    assert_eq!(state.pinned_notes.len(), 1);
    assert_eq!(state.pinned_notes[0].id, "alpha.md");
    assert_eq!(state.recent_notes.len(), 2);

    state.select_note("alpha.conflict-20270102-150000.md".to_string());
    assert!(state.active_note_conflict);
    assert!(
        state
            .recent_notes
            .iter()
            .any(|row| row.id == "alpha.conflict-20270102-150000.md" && row.is_conflict)
    );

    state.toggle_tag_filter("work".to_string());
    assert_eq!(state.active_tag, "work");
    assert_eq!(state.filtered_notes_count, 2);
    assert_eq!(state.pinned_notes.len(), 1);
    assert_eq!(state.pinned_notes[0].id, "alpha.md");
    assert_eq!(state.recent_notes.len(), 1);
    assert_eq!(
        state.recent_notes[0].id,
        "alpha.conflict-20270102-150000.md"
    );
    state.toggle_tag_filter("work".to_string());
    assert!(state.active_tag.is_empty());
    assert_eq!(state.filtered_notes_count, 3);

    state.set_search_query("Weekend".to_string());
    assert_eq!(state.filtered_notes_count, 1);
    assert_eq!(state.recent_notes[0].id, "beta.md");
    state.clear_filters();
    assert_eq!(state.filtered_notes_count, 3);
}

#[test]
fn title_heading_rewrites_and_view_mode_shortcuts_preserve_document_body() {
    assert_eq!(apply_title_heading("", "Fresh"), "# Fresh\n\n");
    assert_eq!(
        apply_title_heading("# Old\r\n\r\nBody\r\n", "Line1\nLine2"),
        "# Line1 Line2\r\n\r\nBody\r\n"
    );
    assert_eq!(
        apply_title_heading("# Old\n\nBody paragraph\n", "New Heading"),
        "# New Heading\n\nBody paragraph\n"
    );
    let cleared = apply_title_heading("# New Heading\n\nBody paragraph\n", "");
    assert_eq!(cleared, "# \n\nBody paragraph\n");
    assert_eq!(
        apply_title_heading(&cleared, "Restored"),
        "# Restored\n\nBody paragraph\n"
    );
    assert_eq!(
        apply_title_heading("Plain line without heading\n", "Added Title"),
        "# Added Title\n\nPlain line without heading\n"
    );

    let now = 1_798_848_000_000_i64;
    assert_eq!(format_relative_time(0, now, "en"), "Just now");
    assert_eq!(format_relative_time(now + 60_000, now, "en"), "Just now");
    assert_eq!(format_relative_time(now - 10_000, now, "en"), "Just now");
    assert_eq!(format_relative_time(now - 10_000, now, "zh-CN"), "刚刚");
    assert_eq!(format_relative_time(now - 300_000, now, "en"), "5m");
    assert_eq!(
        format_relative_time(now - 300_000, now, "zh-CN"),
        "5 分钟前"
    );
    assert_eq!(format_relative_time(now - 7_200_000, now, "en"), "2h");
    assert_eq!(
        format_relative_time(now - 7_200_000, now, "zh-CN"),
        "2 小时前"
    );
    assert_eq!(
        format_relative_time(now - 86_400_000, now, "en"),
        "Yesterday"
    );
    assert_eq!(format_relative_time(now - 86_400_000, now, "zh-CN"), "昨天");
    assert_eq!(format_relative_time(now - 3 * 86_400_000, now, "en"), "3d");
    assert_eq!(
        format_relative_time(now - 10 * 86_400_000, now, "en"),
        "2026-12-23"
    );

    let mut state = State::default();
    assert_eq!(state.view_mode, "edit");
    state.set_view_mode("invalid-mode".to_string());
    assert_eq!(state.view_mode, "edit");
    state.cycle_view_mode();
    assert_eq!(state.view_mode, "split");
    state.cycle_view_mode();
    assert_eq!(state.view_mode, "preview");
    state.cycle_view_mode();
    assert_eq!(state.view_mode, "edit");
    state.toggle_sidebar();
    assert!(state.sidebar_collapsed);
    state.toggle_sidebar();
    assert!(!state.sidebar_collapsed);
}
