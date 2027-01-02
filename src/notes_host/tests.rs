use std::time::Duration;

use spark_core::notes::{NOTES_DIR_NAME, NotesStore};
use spark_core::webdav_sync::{
    MemoryWebDavSecretStore, WEBDAV_STATE_FILE, WebDavConfig, WebDavSyncState,
};
use spark_core::{ItemAction, ItemKind, QueryResponse, SearchItem};

use super::save::schedule_debounced_note_save_with_delay;
use super::sync::{NotesSyncRuntime, compute_sync_snapshot_in, reset_notes_sync_runtime_for_test};
use super::*;

struct NotesHostCleanup {
    config_dir: std::path::PathBuf,
    prev_visible: bool,
    prev_always_on_top: bool,
}

impl NotesHostCleanup {
    fn new() -> Self {
        let config_dir = active_notes_config_dir();
        reset_notes_sync_runtime_for_test();
        let _ = std::fs::remove_dir_all(config_dir.join(NOTES_DIR_NAME));
        let _ = std::fs::remove_file(config_dir.join("preferences.json"));
        let _ = super::super::save_locale_pref("en");
        let _ = super::super::clear_webdav_config();
        let _ = take_notes_open_target();
        let prev_always_on_top = notes_always_on_top();
        set_notes_always_on_top(true);
        Self {
            config_dir,
            prev_visible: super::super::launcher_is_visible(),
            prev_always_on_top,
        }
    }
}

impl Drop for NotesHostCleanup {
    fn drop(&mut self) {
        reset_notes_sync_runtime_for_test();
        let _ = take_notes_open_target();
        set_notes_always_on_top(self.prev_always_on_top);
        let _ = std::fs::remove_dir_all(self.config_dir.join(NOTES_DIR_NAME));
        let _ = std::fs::remove_file(self.config_dir.join("preferences.json"));
        let _ = super::super::clear_webdav_config();
        if self.prev_visible {
            super::super::show_launcher();
        } else {
            super::super::hide_launcher();
        }
        spark_core::set_display_locale("en");
    }
}

#[test]
fn notes_open_options_and_window_visibility_respect_headless_and_float_pin() {
    let _guard = super::super::launcher_test_guard();
    let _cleanup = NotesHostCleanup::new();

    let opts = notes_open_options();
    assert_eq!(opts.label, "notes");
    assert_eq!(opts.route, "/notes");
    assert_eq!(opts.title.as_deref(), Some("Spark Notes"));
    assert_eq!(opts.width, 820.0);
    assert_eq!(opts.height, 560.0);
    assert_eq!(opts.min_size, Some((520.0, 360.0)));
    assert!(!opts.decorations);
    assert!(opts.transparent_titlebar);
    assert!(opts.blurred_background);
    assert!(opts.resizable);
    assert!(opts.always_on_top);
    assert!(opts.focus_if_exists);

    assert!(!set_notes_always_on_top(false));
    assert!(!notes_open_options().always_on_top);
    assert!(set_notes_always_on_top(true));

    super::super::show_launcher();
    open_notes_for(NotesOpenTarget::DailyToday, false);
    assert!(!super::super::launcher_is_visible());
    assert_eq!(take_notes_open_target(), NotesOpenTarget::DailyToday);
    assert_eq!(take_notes_open_target(), NotesOpenTarget::Default);
    close_notes_for(false);
    assert!(!super::super::launcher_is_visible());

    super::super::show_launcher();
    open_notes_for(NotesOpenTarget::NoteId("ideas.md".to_string()), true);
    assert!(super::super::launcher_is_visible());
    assert_eq!(
        take_notes_open_target(),
        NotesOpenTarget::NoteId("ideas.md".to_string())
    );
    super::super::hide_launcher();
    close_notes_for(true);
    assert!(super::super::launcher_is_visible());
}

#[test]
fn format_date_ymd_utc_handles_leap_years_and_boundaries() {
    assert_eq!(format_date_ymd_utc(-1), "1969-12-31");
    assert_eq!(format_date_ymd_utc(-86_400_000), "1969-12-31");
    assert_eq!(format_date_ymd_utc(0), "1970-01-01");
    assert_eq!(format_date_ymd_utc(86_399_999), "1970-01-01");
    assert_eq!(format_date_ymd_utc(86_400_000), "1970-01-02");
    assert_eq!(format_date_ymd_utc(951_782_400_000), "2000-02-29");
    assert_eq!(format_date_ymd_utc(1_709_210_040_000), "2024-02-29");
    assert_eq!(format_date_ymd_utc(1_798_848_000_000), "2027-01-02");
}

#[test]
fn sync_snapshot_transitions_across_local_pending_syncing_synced_conflict_error_and_paused() {
    let tmp = super::super::tests_support::TestTemp::new("spark-notes-sync-snapshot");
    let dir = tmp.path();
    let secrets = MemoryWebDavSecretStore::with_password("super-secret-pw");
    let mut runtime = NotesSyncRuntime::default();

    let snap = compute_sync_snapshot_in(dir, &secrets, &mut runtime);
    assert_eq!(snap.status, "local");
    assert!(!snap.configured);
    assert_eq!(snap.conflict_count, 0);

    let mut cfg = WebDavConfig {
        enabled: true,
        server_url: "https://dav.example.com/dav/".to_string(),
        username: "ada".to_string(),
        password: "super-secret-pw".to_string(),
        auto_sync: true,
        sync_notes: true,
        ..WebDavConfig::default()
    };
    cfg.save_with_secrets(dir, &secrets).unwrap();
    let snap = compute_sync_snapshot_in(dir, &secrets, &mut runtime);
    assert_eq!(snap.status, "pending");
    assert!(snap.configured);

    cfg.last_sync_ms = Some(1_798_848_000_000);
    cfg.last_sync_status = Some("Pushed 2 notes to WebDAV".to_string());
    cfg.save(dir).unwrap();
    let snap = compute_sync_snapshot_in(dir, &secrets, &mut runtime);
    assert_eq!(snap.status, "synced");
    assert_eq!(snap.last_sync_ms, Some(1_798_848_000_000));

    runtime.coordinator.mark_dirty_at(1_798_848_001_000);
    let snap = compute_sync_snapshot_in(dir, &secrets, &mut runtime);
    assert_eq!(snap.status, "pending");

    runtime.in_flight = true;
    let snap = compute_sync_snapshot_in(dir, &secrets, &mut runtime);
    assert_eq!(snap.status, "syncing");
    runtime.in_flight = false;
    runtime.coordinator.record_push_succeeded(1_798_848_016_000);

    runtime.last_error = Some("auth failed for super-secret-pw".to_string());
    let snap = compute_sync_snapshot_in(dir, &secrets, &mut runtime);
    assert_eq!(snap.status, "error");
    assert!(!snap.detail.contains("super-secret-pw"));
    assert!(snap.detail.contains("[REDACTED]"));
    runtime.last_error = None;

    let store = NotesStore::new(dir);
    store.save_note("roadmap.md", "# Roadmap\n").unwrap();
    store
        .save_note("roadmap.conflict-20270102-120000.md", "# Roadmap remote\n")
        .unwrap();
    let snap = compute_sync_snapshot_in(dir, &secrets, &mut runtime);
    assert_eq!(snap.status, "conflict");
    assert_eq!(snap.conflict_count, 1);

    // Persisted `last_conflict_count` in `webdav_state.json` also keeps conflict status active.
    store
        .delete_note("roadmap.conflict-20270102-120000.md")
        .unwrap();
    let mut state = WebDavSyncState {
        last_conflict_count: 2,
        ..WebDavSyncState::default()
    };
    state.save(dir).unwrap();
    let snap = compute_sync_snapshot_in(dir, &secrets, &mut runtime);
    assert_eq!(snap.status, "conflict");
    assert_eq!(snap.conflict_count, 2);

    state.last_conflict_count = 0;
    state.save(dir).unwrap();
    let snap = compute_sync_snapshot_in(dir, &secrets, &mut runtime);
    assert_eq!(snap.status, "synced");
    assert_eq!(snap.conflict_count, 0);

    // Pausing Quick Notes sync (`sync_notes = false`) keeps `configured` true while status is `local`.
    cfg.sync_notes = false;
    cfg.save(dir).unwrap();
    let snap = compute_sync_snapshot_in(dir, &secrets, &mut runtime);
    assert!(snap.configured);
    assert!(!snap.sync_notes_enabled);
    assert_eq!(snap.status, "local");
    let _ = std::fs::remove_file(dir.join(WEBDAV_STATE_FILE));
}

#[test]
fn debounced_note_save_supersedes_in_flight_edits_persists_final_text_and_surfaces_write_errors() {
    let _guard = super::super::launcher_test_guard();
    let cleanup = NotesHostCleanup::new();
    let store = NotesStore::new(&cleanup.config_dir);
    let created = store.create_note(Some("Draft"), "Initial").unwrap();

    let runtime = super::super::install();
    let (out1, out2, bad) = runtime.tokio.block_on(async {
        let mut first = schedule_debounced_note_save_with_delay(
            created.id.clone(),
            "# Draft\n\nintermediate".to_string(),
            1,
            Duration::from_secs(30),
        );
        tokio::select! {
            biased;
            unexpected = &mut first => panic!("30s debounce must not finish early: {unexpected:?}"),
            () = tokio::task::yield_now() => {}
        }
        let second = schedule_debounced_note_save_with_delay(
            created.id.clone(),
            "# Draft\n\nfinal saved text".to_string(),
            2,
            Duration::ZERO,
        );
        let (o1, o2) = tokio::time::timeout(Duration::from_secs(2), async {
            tokio::join!(first, second)
        })
        .await
        .expect("superseding save must cancel in-flight timer immediately");

        let invalid = schedule_debounced_note_save_with_delay(
            "../escape.md".to_string(),
            "rejected".to_string(),
            3,
            Duration::ZERO,
        )
        .await;
        (o1, o2, invalid)
    });

    assert!(out1.stale);
    assert_eq!(out1.generation, 1);
    assert!(!out2.stale && out2.ok);
    assert_eq!(out2.generation, 2);
    assert_eq!(out2.note_id, created.id);
    assert!(out2.modified_ms > 0);
    assert!(out2.error.is_empty());

    let loaded = store.get_note(&created.id).unwrap();
    assert_eq!(loaded.content, "# Draft\n\nfinal saved text");

    assert!(!bad.stale && !bad.ok);
    assert_eq!(bad.generation, 3);
    assert!(bad.error.contains(".."));
}

#[test]
fn launcher_note_augmentation_and_execution_wire_floating_window_actions_cleanly() {
    let _guard = super::super::launcher_test_guard();
    let cleanup = NotesHostCleanup::new();
    let store = NotesStore::new(&cleanup.config_dir);
    store
        .save_note("alpha.md", "# Alpha Plan\nShip #spark notes\n")
        .unwrap();

    let wasm_note = SearchItem {
        id: "quick-notes:note:alpha.md".to_string(),
        title: "Alpha Plan".to_string(),
        subtitle: "alpha.md · Ship #spark notes".to_string(),
        kind: ItemKind::Plugin,
        icon_key: "file".to_string(),
        path: None,
        preview_text: None,
        badge: Some("#spark".to_string()),
        autocomplete: None,
        score: 5_000,
        primary_action: ItemAction::CopyText {
            text: "# Alpha Plan".to_string(),
        },
        secondary_actions: Vec::new(),
        control: None,
    };
    let augmented = augment_notes_response(
        "note ",
        QueryResponse {
            generation: 1,
            trigger_badge: None,
            items: vec![wasm_note],
            status_hint: String::new(),
        },
    );
    assert_eq!(
        augmented.trigger_badge.as_ref().map(|b| b.keyword.as_str()),
        Some("note")
    );
    assert_eq!(augmented.items[0].id, "spark-notes:open-window");
    assert_eq!(
        augmented.items[0]
            .secondary_actions
            .iter()
            .map(|a| a.id.as_str())
            .collect::<Vec<_>>(),
        vec!["new-note", "daily-note"]
    );
    assert_eq!(
        augmented.items[1].secondary_actions[0].action,
        ItemAction::ExecutePlugin {
            plugin_id: NOTES_HOST_PLUGIN_ID.to_string(),
            action_id: "open-note".to_string(),
            payload: "alpha.md".to_string(),
        }
    );

    let fallback = augment_notes_response(
        "note #spark",
        QueryResponse {
            generation: 2,
            trigger_badge: None,
            items: Vec::new(),
            status_hint: String::new(),
        },
    );
    assert_eq!(fallback.items[0].id, "spark-notes:note:alpha.md");
    assert_eq!(fallback.items[1].id, "spark-notes:open-window");
    assert_eq!(
        fallback.items[0].primary_action,
        ItemAction::ExecutePlugin {
            plugin_id: NOTES_HOST_PLUGIN_ID.to_string(),
            action_id: "open-note".to_string(),
            payload: "alpha.md".to_string(),
        }
    );

    let global = augment_notes_response(
        "quick notes",
        QueryResponse {
            generation: 3,
            trigger_badge: None,
            items: Vec::new(),
            status_hint: String::new(),
        },
    );
    assert_eq!(global.items[0].id, "spark-notes:open-window");
    let unrelated = augment_notes_response(
        "notebook",
        QueryResponse {
            generation: 4,
            trigger_badge: None,
            items: Vec::new(),
            status_hint: String::new(),
        },
    );
    assert!(unrelated.items.is_empty());

    let runtime = super::super::install();
    let fb = execute_launcher_notes_action(
        "note alpha",
        "spark-notes:note:alpha.md",
        "open-note",
        "alpha.md",
        &runtime.engine,
    );
    assert_eq!(fb.toast, "Opened in Quick Notes");
    assert_eq!(
        take_notes_open_target(),
        NotesOpenTarget::NoteId("alpha.md".to_string())
    );
}
