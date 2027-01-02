use spark_core::notes::NOTES_DIR_NAME;

use super::super::State;
use crate::runtime_bridge::{self as rb, NotesOpenTarget, NotesSyncFeedback, NotesSyncSnapshot};

struct NotesSyncStateCleanup {
    config_dir: std::path::PathBuf,
    prev_visible: bool,
    prev_always_on_top: bool,
    prev_settings_tab: String,
    _clipboard: rb::HermeticClipboardGuard,
}

impl NotesSyncStateCleanup {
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

impl Drop for NotesSyncStateCleanup {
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
fn debounced_editor_save_updates_live_metrics_handles_save_outcomes_and_flushes_on_switch_or_close()
{
    let _guard = rb::launcher_test_guard();
    let _cleanup = NotesSyncStateCleanup::new();

    let store = rb::active_notes_store();
    store.save_note("first.md", "# First\n\nInitial\n").unwrap();
    store.save_note("second.md", "# Second\n\nOther\n").unwrap();

    let mut state = State::default();
    rb::stage_notes_open_target(NotesOpenTarget::NoteId("first.md".to_string()));
    state.load_notes();
    assert_eq!(state.active_note_id, "first.md");
    assert_eq!(state.save_status, "saved");

    let _pending_future = state.on_editor_change(
        "# First Updated\n\n- [x] Done task\n- [ ] Open task #focus\n".to_string(),
    );
    assert_eq!(state.save_status, "saving");
    assert_eq!(state.editor_title, "First Updated");
    assert_eq!(state.completed_tasks, 1);
    assert_eq!(state.total_tasks, 2);
    assert_eq!(state.word_count, 7);
    assert_eq!(state.char_count, 56);
    let live_row = state
        .recent_notes
        .iter()
        .find(|row| row.id == "first.md")
        .expect("first.md row");
    assert_eq!(live_row.title, "First Updated");
    assert_eq!(live_row.primary_tag, "#focus");
    assert_eq!(live_row.tasks_badge, "1/2");

    // Stale or older-generation save outcomes must be ignored without clearing `saving`.
    let active_gen = state.save_generation;
    state.apply_save_outcome(rb::NotesSaveOutcome::stale(active_gen));
    assert_eq!(state.save_status, "saving");
    state.apply_save_outcome(rb::NotesSaveOutcome {
        generation: active_gen.saturating_sub(1),
        stale: false,
        ok: false,
        note_id: "first.md".to_string(),
        modified_ms: 0,
        error: "outdated failure".to_string(),
        sync: NotesSyncSnapshot::default(),
    });
    assert_eq!(state.save_status, "saving");

    // Current-generation write failure surfaces `error` status and diagnostic toast.
    state.apply_save_outcome(rb::NotesSaveOutcome {
        generation: active_gen,
        stale: false,
        ok: false,
        note_id: "first.md".to_string(),
        modified_ms: 0,
        error: "disk full".to_string(),
        sync: NotesSyncSnapshot::default(),
    });
    assert_eq!(state.save_status, "error");
    assert_eq!(state.status_toast, "Auto-save failed: disk full");

    // Re-editing and switching to `second.md` flushes `first.md` synchronously.
    drop(state.on_editor_change(
        "# First Updated\n\n- [x] Done task\n- [ ] Open task #focus\nSaved on switch\n".to_string(),
    ));
    state.select_note("second.md".to_string());
    assert_eq!(state.active_note_id, "second.md");
    assert_eq!(state.save_status, "saved");
    let flushed_first = store.get_note("first.md").unwrap();
    assert!(flushed_first.content.contains("Saved on switch"));
    assert_eq!(flushed_first.title, "First Updated");

    // Editing `second.md` and closing window (`close_notes`) also flushes synchronously.
    let _pending_second = state.on_title_change("Second Final Title".to_string());
    assert_eq!(state.save_status, "saving");
    state.close_notes();
    assert_eq!(state.save_status, "saved");
    let flushed_second = store.get_note("second.md").unwrap();
    assert_eq!(flushed_second.title, "Second Final Title");
    assert!(flushed_second.content.starts_with("# Second Final Title"));
}

#[test]
fn typing_into_empty_vault_creates_note_and_sync_status_transitions_including_errors() {
    let _guard = rb::launcher_test_guard();
    let _cleanup = NotesSyncStateCleanup::new();

    let mut state = State::default();
    state.load_notes();
    assert!(state.active_note_id.is_empty());
    assert_eq!(state.sync_status, "local");

    state.copy_markdown();
    assert!(state.status_toast.is_empty());

    let draft = "# Instant Idea\nCapture fast #spark\n".to_string();
    drop(state.on_editor_change(draft.clone()));
    assert!(!state.active_note_id.is_empty());
    assert_eq!(state.total_notes_count, 1);
    assert_eq!(state.editor_title, "Instant Idea");

    state.on_locale_changed("zh-CN".to_string());
    state.copy_markdown();
    assert_eq!(state.status_toast, "已复制 Markdown");
    assert_eq!(rb::read_hermetic_clipboard(), draft);

    let unconfigured_fb = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap()
        .block_on(state.sync_now());
    assert!(!unconfigured_fb.ok);
    assert_eq!(unconfigured_fb.message, "请在设置 → 同步中配置 WebDAV");
    assert_eq!(state.status_toast, "请在设置 → 同步中配置 WebDAV");
    assert_eq!(rb::current_settings_tab(), "sync");

    rb::save_webdav_config(&rb::WebDavDraft {
        server_url: "https://dav.example.com/dav/".to_string(),
        username: "ada".to_string(),
        password: "secret-password".to_string(),
        remote_path: "spark/spark-config.json".to_string(),
        auto_sync: true,
        allow_insecure_http: false,
    })
    .unwrap();

    state.on_config_changed();
    assert!(state.sync_configured);
    assert_eq!(state.sync_status, "pending");

    state.apply_sync_feedback(NotesSyncFeedback {
        ok: true,
        message: "Synced 1 note".to_string(),
        snapshot: NotesSyncSnapshot {
            status: "synced".to_string(),
            configured: true,
            auto_sync: true,
            sync_notes_enabled: true,
            conflict_count: 0,
            last_sync_ms: Some(1_798_848_000_000),
            detail: "Synced 1 note".to_string(),
        },
    });
    assert_eq!(state.sync_status, "synced");
    assert_eq!(state.status_toast, "Synced 1 note");

    state.apply_sync_feedback(NotesSyncFeedback {
        ok: true,
        message: "Merged with 1 conflict".to_string(),
        snapshot: NotesSyncSnapshot {
            status: "conflict".to_string(),
            configured: true,
            auto_sync: true,
            sync_notes_enabled: true,
            conflict_count: 1,
            last_sync_ms: Some(1_798_848_010_000),
            detail: "Merged with 1 conflict".to_string(),
        },
    });
    assert_eq!(state.sync_status, "conflict");
    assert_eq!(state.sync_conflict_count, 1);

    drop(state.on_editor_change("# Instant Idea\nUnsaved local draft\n".to_string()));
    state.apply_sync_feedback(NotesSyncFeedback {
        ok: false,
        message: "HTTP 503 Service Unavailable".to_string(),
        snapshot: NotesSyncSnapshot {
            status: "error".to_string(),
            configured: true,
            auto_sync: true,
            sync_notes_enabled: true,
            conflict_count: 0,
            last_sync_ms: Some(1_798_848_010_000),
            detail: "HTTP 503 Service Unavailable".to_string(),
        },
    });
    assert_eq!(state.sync_status, "error");
    assert_eq!(state.status_toast, "HTTP 503 Service Unavailable");
    assert!(state.editor_content.contains("Unsaved local draft"));

    rb::stage_notes_open_target(NotesOpenTarget::DailyToday);
    state.on_summoned();
    assert!(state.active_note_daily);
}
