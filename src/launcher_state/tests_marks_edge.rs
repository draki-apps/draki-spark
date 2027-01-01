#![cfg(test)]
use spark_core::MarkKind;

use super::super::*;
use super::marks::infer_mark_from_display_item;
use super::tests_support::*;
use crate::runtime_bridge as rb;

fn seed_mark(slot: char, label: &str, kind: MarkKind, target: &str) {
    let icon = match kind {
        MarkKind::Dir => "folder",
        MarkKind::File => "file",
        MarkKind::App => "app",
        MarkKind::Url => "globe",
    };
    rb::save_mark(slot, label.into(), kind, target.into(), icon.into()).unwrap();
}

fn poll_action(future: rb::ActionFuture) -> rb::ActionFeedback {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("action test runtime");
    runtime.block_on(future)
}

fn display_row(
    id: &str,
    title: &str,
    kind: &str,
    action: &str,
    path: &str,
    subtitle: &str,
    autocomplete: &str,
) -> DisplayItem {
    DisplayItem {
        id: id.to_string(),
        title: title.to_string(),
        subtitle: subtitle.to_string(),
        kind: kind.to_string(),
        icon_key: kind.to_string(),
        path: path.to_string(),
        autocomplete: autocomplete.to_string(),
        primary_action: action.to_string(),
        ..DisplayItem::default()
    }
}

#[test]
fn non_pinnable_items_are_rejected_with_clear_toast() {
    let _guard = rb::launcher_test_guard();
    let _marks = rb::ClearMarksGuard::new();

    let mut calc = footer_item("calc", "calc", "copy_text", "", false, false, "42");
    calc.title = "42".to_string();
    let mut clip = footer_item("clip", "clipboard", "paste_text", "", false, false, "");
    clip.title = "Copied line".to_string();
    let mut sys = footer_item("sys", "system", "run_system", "", false, false, "");
    sys.title = "Sleep".to_string();

    let mut state = State::default();
    state.apply_search_snapshot(footer_snapshot(vec![calc, clip, sys]));
    state.vim_normal = true;

    for idx in 0..3 {
        state.selected_index = idx;
        state.sync_selection();
        drop(state.mark_key("m".into()));
        assert!(
            state.mark_mode.is_empty(),
            "row {idx} must not enter mark set"
        );
        assert_eq!(
            state.status_toast,
            "Select a file, folder, app, or URL to pin"
        );
    }
    assert!(rb::list_marks().is_empty());
}

#[test]
fn non_pinnable_variants_and_dir_normalization_boundaries() {
    let _guard = rb::launcher_test_guard();
    let _marks = rb::ClearMarksGuard::new();

    let rejected = vec![
        display_row(
            "set-1",
            "Display",
            "setting",
            "open_path",
            "/System/Settings",
            "",
            "",
        ),
        display_row(
            "perm-1",
            "Grant",
            "plugin",
            "request_os_permission",
            "",
            "",
            "",
        ),
        display_row(
            "spark-marks:empty",
            "No marks",
            "plugin",
            "execute_plugin",
            "",
            "",
            "",
        ),
        display_row(
            "file-buffer:copy",
            "Copy all",
            "plugin",
            "execute_plugin",
            "/tmp/a",
            "",
            "",
        ),
        display_row("app-empty", "Ghost", "app", "open_path", "", "", ""),
        display_row(
            "js-url",
            "XSS",
            "web",
            "open_url",
            "",
            "javascript:alert(1)",
            "",
        ),
        display_row(
            "file-url",
            "Local",
            "web",
            "open_url",
            "",
            "file:///etc/passwd",
            "",
        ),
        display_row(
            "ftp-url",
            "FTP",
            "web",
            "open_url",
            "",
            "ftp://example.com",
            "",
        ),
    ];
    for item in &rejected {
        assert_eq!(
            infer_mark_from_display_item(item),
            None,
            "item `{}` must not be pinnable",
            item.id
        );
    }

    // Empty launcher list rejects `m` cleanly with clear toast.
    let mut empty_state = State {
        vim_normal: true,
        ..State::default()
    };
    drop(empty_state.mark_key("m".into()));
    assert!(empty_state.mark_mode.is_empty());
    assert_eq!(
        empty_state.status_toast,
        "Select a file, folder, app, or URL to pin"
    );

    // Directory target normalization strips trailing slashes except `/` and maps `~/` -> `~`.
    let trailing = display_row("d1", "Docs", "folder", "open_path", "/tmp/Docs/", "", "");
    assert_eq!(
        infer_mark_from_display_item(&trailing),
        Some((
            "Docs".into(),
            MarkKind::Dir,
            "/tmp/Docs".into(),
            "folder".into()
        ))
    );

    let home = display_row("d2", "Home", "folder", "open_path", "~/", "", "");
    assert_eq!(
        infer_mark_from_display_item(&home),
        Some(("Home".into(), MarkKind::Dir, "~".into(), "folder".into()))
    );

    let root = display_row("d3", "Root", "folder", "open_path", "/", "", "");
    assert_eq!(
        infer_mark_from_display_item(&root),
        Some(("Root".into(), MarkKind::Dir, "/".into(), "folder".into()))
    );

    let complete = display_row(
        "d4",
        "Projects",
        "plugin",
        "complete_query",
        "",
        "",
        "~/Projects/",
    );
    assert_eq!(
        infer_mark_from_display_item(&complete),
        Some((
            "Projects".into(),
            MarkKind::Dir,
            "~/Projects".into(),
            "folder".into()
        ))
    );
}

#[test]
fn keyboard_mark_boundaries_and_jump_history_integration() {
    let _guard = rb::launcher_test_guard();
    let _marks = rb::ClearMarksGuard::new();
    let dir = TestTemp::new("spark-mark-edge");
    let alpha = dir.path().join("Alpha");
    let beta = dir.path().join("Beta");
    std::fs::create_dir_all(&alpha).unwrap();
    std::fs::create_dir_all(&beta).unwrap();
    let alpha_path = alpha.display().to_string();
    let beta_path = beta.display().to_string();

    let mut folder_item = footer_item("alpha", "folder", "open_path", &alpha_path, true, true, "");
    folder_item.title = "Alpha".to_string();
    let mut snap = footer_snapshot(vec![folder_item]);
    snap.query = "alpha".to_string();

    let mut state = State::default();
    state.apply_search_snapshot(snap);
    state.vim_normal = true;

    // Uppercase `M` enters set mode; invalid slot keys stay in set mode without saving.
    drop(state.mark_key("M".into()));
    assert_eq!(state.mark_mode, "set");
    for bad in ["1", "Enter", "ab"] {
        drop(state.mark_key(bad.into()));
        assert_eq!(
            state.mark_mode, "set",
            "key `{bad}` must keep mark_mode=set"
        );
        assert!(rb::list_marks().is_empty());
    }

    // Uppercase `A` normalizes to lowercase slot `'a`.
    drop(state.mark_key("A".into()));
    assert!(state.mark_mode.is_empty());
    assert_eq!(state.status_toast, "Pinned Alpha to 'a");
    assert_eq!(rb::get_mark('a').unwrap().slot, 'a');

    // `Enter` in jump mode with empty store restores prior list with toast.
    rb::clear_marks_for_test();
    drop(state.mark_key("'".into()));
    assert_eq!(state.items[0].id, "spark-marks:empty");
    drop(state.mark_key("Enter".into()));
    assert!(state.mark_mode.is_empty());
    assert_eq!(state.status_toast, "No marks pinned yet");
    assert_eq!(state.items[0].id, "alpha");

    // `Enter` in jump mode jumps to the selected mark (`'b`), and `jump_history(-1)` returns.
    seed_mark('a', "Alpha", MarkKind::Dir, &alpha_path);
    seed_mark('b', "Beta", MarkKind::Dir, &beta_path);
    drop(state.mark_key("'".into()));
    assert_eq!(state.items.len(), 2);
    state.selected_index = 1;
    state.sync_selection();
    let jumped = poll_search(state.mark_key("Enter".into()));
    assert!(!jumped.stale);
    state.apply_search_snapshot(jumped);
    assert_eq!(state.trigger_kind, "files");
    assert_eq!(
        state.query,
        format!("{}/", spark_core::files::shorten_home_path(&beta_path))
    );

    let back = poll_search(state.jump_history(-1));
    assert!(!back.stale);
    assert_eq!(back.query, "alpha");

    // Deleting under `trigger_kind == "marks"` updates items, clamps index, and handles missing slot.
    state.vim_normal = false;
    let mk_snap = poll_search(state.set_query("mk ".into()));
    state.apply_search_snapshot(mk_snap);
    assert_eq!(state.trigger_kind, "marks");
    assert_eq!(state.items.len(), 2);
    state.selected_index = 1;
    state.sync_selection();

    state.delete_mark_slot("z".into());
    assert_eq!(state.status_toast, "No mark set on 'z");
    assert_eq!(state.items.len(), 2);

    state.delete_mark_slot("b".into());
    assert_eq!(state.status_toast, "Removed mark 'b");
    assert_eq!(state.items.len(), 1);
    assert_eq!(state.selected_index, 0);
    assert_eq!(state.items[0].id, "spark-marks:slot:a");
}

#[test]
fn runtime_bridge_marks_queries_and_activation_feedback() {
    let _guard = rb::launcher_test_guard();
    let _marks = rb::ClearMarksGuard::new();
    let dir = TestTemp::new("spark-mark-rb");
    let note = dir.path().join("note.txt");
    std::fs::write(&note, b"hi").unwrap();
    let dir_path = dir.path().display().to_string();
    let note_path = note.display().to_string();

    // Empty `mk ` + activating `spark-marks:empty` returns toast.
    let empty_snap = poll_search(rb::search_async("mk ".into()));
    assert_eq!(empty_snap.trigger_kind, "marks");
    assert_eq!(empty_snap.items[0].id, "spark-marks:empty");
    let empty_fb = poll_action(rb::activate_async("spark-marks:empty".into()));
    assert_eq!(empty_fb.toast, "No marks pinned yet");

    // Non-marks prefix `mkdir` must not trigger marks.
    let non_mark = poll_search(rb::search_async("mkdir".into()));
    assert_ne!(non_mark.trigger_kind, "marks");

    seed_mark('d', "Dir", MarkKind::Dir, &dir_path);
    seed_mark('f', "note.txt", MarkKind::File, &note_path);

    // Uppercase `MK ` lists marks; non-matching `mk zzz` and `'zzz` return `no_match`.
    let upper = poll_search(rb::search_async("MK ".into()));
    assert_eq!(upper.trigger_kind, "marks");
    assert_eq!(upper.items.len(), 2);

    for query in ["mk zzz", "'zzz"] {
        let snap = poll_search(rb::search_async(query.into()));
        assert_eq!(snap.trigger_kind, "marks");
        assert_eq!(snap.items.len(), 1);
        assert_eq!(snap.items[0].id, "spark-marks:no_match");
    }
    let no_match_fb = poll_action(rb::activate_async("spark-marks:no_match".into()));
    assert_eq!(no_match_fb.toast, "No marks match");

    // Primary activation on Dir mark refreshes into `files` browse query.
    let dir_fb = poll_action(rb::activate_async("spark-marks:slot:d".into()));
    assert!(dir_fb.refresh);
    assert_eq!(dir_fb.search.trigger_kind, "files");
    assert!(dir_fb.search.query.ends_with('/'));

    // Primary activation on File mark opens file and logs it; missing slot reports toast.
    let file_fb = poll_action(rb::activate_async("spark-marks:slot:f".into()));
    assert!(!file_fb.refresh);
    assert_eq!(file_fb.toast, "Opened 'f · note.txt");
    assert_eq!(rb::take_mark_open_log(), vec![(MarkKind::File, note_path)]);

    let missing_fb = poll_action(rb::activate_async("spark-marks:slot:z".into()));
    assert_eq!(missing_fb.toast, "No mark set on 'z");

    // Secondary slot 0 removes `'f` and refreshes `mk ` results cleanly.
    let _ = poll_search(rb::search_async("mk ".into()));
    rb::reset_secondary_slot_guard();
    let rm_fb = poll_action(rb::activate_secondary_async("spark-marks:slot:f".into(), 0));
    assert!(rm_fb.refresh);
    assert_eq!(rm_fb.toast, "Removed mark 'f");
    assert_eq!(rm_fb.search.items.len(), 1);
    assert_eq!(rm_fb.search.items[0].id, "spark-marks:slot:d");
}
