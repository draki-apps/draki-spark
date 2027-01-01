#![cfg(test)]
use spark_core::MarkKind;

use super::super::*;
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

fn path_item(id: &str, title: &str, kind: &str, path: &str, ac: &str) -> rb::SnapshotItem {
    let mut item = footer_item(id, kind, "open_path", path, true, true, ac);
    item.title = title.to_string();
    item
}

fn run_query(state: &mut State, query: &str) {
    let snap = poll_search(state.set_query(query.to_string()));
    state.apply_search_snapshot(snap);
}

#[test]
fn pin_mark_with_m_plus_letter_overwrites_and_caps_stacked_chips() {
    let _guard = rb::launcher_test_guard();
    let _marks = rb::ClearMarksGuard::new();
    let dir = TestTemp::new("spark-mark-pin");
    let docs_dir = dir.path().join("Docs");
    std::fs::create_dir_all(&docs_dir).unwrap();
    let notes_file = dir.path().join("notes.md");
    std::fs::write(&notes_file, b"# Notes").unwrap();
    let docs_path = docs_dir.display().to_string();
    let notes_path = notes_file.display().to_string();

    let mut state = State::default();
    state.apply_search_snapshot(footer_snapshot(vec![
        path_item(
            "docs",
            "Docs",
            "folder",
            &docs_path,
            &format!("{docs_path}/"),
        ),
        path_item("notes", "notes.md", "file", &notes_path, ""),
    ]));
    state.vim_normal = true;

    drop(state.mark_key("m".into()));
    assert_eq!(state.mark_mode, "set");
    assert_eq!(state.status_toast, "Press a–z to pin Docs (Esc to cancel)");

    drop(state.mark_key("a".into()));
    assert!(state.mark_mode.is_empty());
    assert_eq!(state.status_toast, "Pinned Docs to 'a");
    assert_eq!(state.mark_chips.len(), 1);
    assert_eq!(state.mark_chips[0].slot, "a");
    assert_eq!(state.mark_chips[0].label, "Docs");
    assert_eq!(state.mark_chips[0].kind, "dir");
    assert_eq!(
        state.mark_chips[0].target,
        spark_core::files::shorten_home_path(&docs_path)
    );

    // Overwrite slot `'a` with the selected file and verify full chip + store updates.
    state.selected_index = 1;
    state.sync_selection();
    drop(state.mark_key("m".into()));
    drop(state.mark_key("a".into()));
    assert_eq!(state.status_toast, "Pinned notes.md to 'a");
    let overwritten = rb::get_mark('a').unwrap();
    assert_eq!(overwritten.kind, MarkKind::File);
    assert_eq!(overwritten.label, "notes.md");
    assert_eq!(overwritten.target, notes_path);
    assert_eq!(state.mark_chips[0].label, "notes.md");
    assert_eq!(state.mark_chips[0].kind, "file");
    assert_eq!(
        state.mark_chips[0].target,
        spark_core::files::shorten_home_path(&notes_path)
    );

    // Stacked chips cap at 5 in ascending slot order even when 6 marks exist.
    for slot in ['b', 'c', 'd', 'e', 'f'] {
        seed_mark(slot, &format!("Mark {slot}"), MarkKind::Dir, &docs_path);
    }
    state.refresh_mark_chips();
    let slots: Vec<&str> = state.mark_chips.iter().map(|c| c.slot.as_str()).collect();
    assert_eq!(slots, vec!["a", "b", "c", "d", "e"]);
}

#[test]
fn quote_jump_mode_replaces_list_and_escape_restores_previous_state() {
    let _guard = rb::launcher_test_guard();
    let _marks = rb::ClearMarksGuard::new();
    rb::show_launcher();
    let dir = TestTemp::new("spark-mark-esc");
    seed_mark(
        'w',
        "Workspace",
        MarkKind::Dir,
        &dir.path().display().to_string(),
    );

    let mut state = State::default();
    state.apply_search_snapshot(footer_snapshot(vec![
        path_item("first", "first.txt", "file", "/tmp/first.txt", ""),
        path_item("second", "second.txt", "file", "/tmp/second.txt", ""),
    ]));
    state.selected_index = 1;
    state.sync_selection();
    state.preview_open = true;
    state.status_toast = "Prior toast".to_string();
    state.vim_normal = true;

    // Entering `'` replaces the list with pinned marks and clears preview.
    drop(state.mark_key("'".into()));
    assert_eq!(state.mark_mode, "jump");
    assert!(!state.preview_open);
    assert_eq!(state.items.len(), 1);
    assert_eq!(state.items[0].id, "spark-marks:slot:w");
    assert_eq!(state.items[0].title, "'w  Workspace");
    assert_eq!(state.items[0].badge, "Folder");
    assert_eq!(
        state.status_toast,
        "1 marks · press a–z to jump, ⌫ to remove, Esc to cancel"
    );

    // Escape cancels jump mode and restores items, selection, preview_open, and status_toast.
    drop(state.handle_escape());
    assert!(state.mark_mode.is_empty());
    assert!(state.vim_normal);
    assert!(rb::launcher_is_visible());
    assert_eq!(state.items.len(), 2);
    assert_eq!(state.items[0].id, "first");
    assert_eq!(state.items[1].id, "second");
    assert_eq!(state.selected_index, 1);
    assert!(state.preview_open);
    assert_eq!(state.status_toast, "Prior toast");

    // Escape also cancels `mark_mode == "set"`, clears prompt toast, and keeps Vim Normal active.
    drop(state.mark_key("m".into()));
    assert_eq!(state.mark_mode, "set");
    assert_eq!(
        state.status_toast,
        "Press a–z to pin second.txt (Esc to cancel)"
    );
    drop(state.handle_escape());
    assert!(state.mark_mode.is_empty());
    assert!(state.status_toast.is_empty());
    assert!(state.vim_normal);
    assert!(rb::launcher_is_visible());
}

#[test]
fn jump_mark_handles_dir_file_app_url_missing_slot_and_chip_click() {
    let _guard = rb::launcher_test_guard();
    let _marks = rb::ClearMarksGuard::new();
    let dir = TestTemp::new("spark-mark-jump");
    let sub_dir = dir.path().join("Projects");
    std::fs::create_dir_all(&sub_dir).unwrap();
    let readme = sub_dir.join("README.md");
    std::fs::write(&readme, b"hello").unwrap();
    let fake_app = dir.path().join("Demo.app");
    std::fs::create_dir_all(&fake_app).unwrap();
    let fake_app_path = fake_app.display().to_string();

    // Pass `kind = "folder"` so `is_app_bundle()` genuinely wins over `infer_dir_target`.
    let app_item = path_item("demo-app", "Demo", "folder", &fake_app_path, "");
    let mut url_item = footer_item("docs-url", "web", "open_url", "", false, false, "");
    url_item.title = "Rust Docs".to_string();
    url_item.subtitle = "https://docs.rs/spark".to_string();

    let mut state = State::default();
    state.apply_search_snapshot(footer_snapshot(vec![app_item, url_item]));
    state.vim_normal = true;

    drop(state.mark_key("m".into()));
    drop(state.mark_key("a".into()));
    let saved_app = rb::get_mark('a').unwrap();
    assert_eq!(saved_app.kind, MarkKind::App);
    assert_eq!(saved_app.label, "Demo");
    assert_eq!(saved_app.target, fake_app_path);
    assert_eq!(saved_app.icon_key, "app");

    state.selected_index = 1;
    state.sync_selection();
    drop(state.mark_key("m".into()));
    drop(state.mark_key("u".into()));
    let saved_url = rb::get_mark('u').unwrap();
    assert_eq!(saved_url.kind, MarkKind::Url);
    assert_eq!(saved_url.label, "Rust Docs");
    assert_eq!(saved_url.target, "https://docs.rs/spark");
    assert_eq!(saved_url.icon_key, "globe");

    seed_mark(
        'd',
        "Projects",
        MarkKind::Dir,
        &sub_dir.display().to_string(),
    );
    seed_mark(
        'f',
        "README.md",
        MarkKind::File,
        &readme.display().to_string(),
    );

    for (slot, toast) in [
        ("f", "Opened 'f · README.md"),
        ("a", "Opened 'a · Demo"),
        ("u", "Opened 'u · Rust Docs"),
    ] {
        rb::show_launcher();
        drop(state.mark_key("'".into()));
        drop(state.mark_key(slot.into()));
        assert!(state.mark_mode.is_empty());
        assert_eq!(state.status_toast, toast);
        assert!(!rb::launcher_is_visible());
    }

    assert_eq!(
        rb::take_mark_open_log(),
        vec![
            (MarkKind::File, readme.display().to_string()),
            (MarkKind::App, fake_app_path),
            (MarkKind::Url, "https://docs.rs/spark".to_string()),
        ]
    );

    // Unassigned slot restores prior items, keeps launcher visible, and reports toast.
    rb::show_launcher();
    drop(state.mark_key("'".into()));
    drop(state.mark_key("z".into()));
    assert!(state.mark_mode.is_empty());
    assert!(rb::launcher_is_visible());
    assert_eq!(state.status_toast, "No mark set on 'z");
    assert_eq!(state.items.len(), 2);

    // Dir mark keeps Spark open, does not call external opener, and browses `<dir>/`.
    let expected_query = format!(
        "{}/",
        spark_core::files::shorten_home_path(&sub_dir.display().to_string())
    );
    let browse = poll_search(state.jump_mark_slot("d".into()));
    assert!(!browse.stale);
    state.apply_search_snapshot(browse);
    assert!(rb::launcher_is_visible());
    assert!(rb::take_mark_open_log().is_empty());
    assert_eq!(state.trigger_kind, "files");
    assert_eq!(state.query, expected_query);
    assert!(state.preview_open);
    assert!(state.items.iter().any(|item| item.title == "README.md"));
}

#[test]
fn mk_and_quote_triggers_list_filter_and_backspace_deletes_marks() {
    let _guard = rb::launcher_test_guard();
    let _marks = rb::ClearMarksGuard::new();

    let mut state = State::default();
    run_query(&mut state, "mk ");
    assert_eq!(state.trigger_kind, "marks");
    assert_eq!(state.trigger_label, "Marks");
    assert_eq!(state.items.len(), 1);
    assert_eq!(state.items[0].id, "spark-marks:empty");

    // Deterministic targets ensure `'w` matches both rows and prioritizes exact slot `'w`.
    seed_mark('a', "Workspace Alpha", MarkKind::Dir, "/workspace/alpha");
    seed_mark(
        'w',
        "Web Portal",
        MarkKind::Url,
        "https://example.org/portal",
    );

    run_query(&mut state, "mk ");
    assert_eq!(state.items.len(), 2);
    assert_eq!(state.items[0].id, "spark-marks:slot:a");
    assert_eq!(state.items[0].secondary_actions[0].label, "Remove Mark 'a");
    assert_eq!(state.items[1].id, "spark-marks:slot:w");

    run_query(&mut state, "mk portal");
    assert_eq!(state.items.len(), 1);
    assert_eq!(state.items[0].id, "spark-marks:slot:w");

    run_query(&mut state, "'w");
    assert_eq!(state.trigger_kind, "marks");
    assert_eq!(state.items.len(), 2);
    assert_eq!(state.items[0].id, "spark-marks:slot:w");
    assert_eq!(state.items[1].id, "spark-marks:slot:a");

    run_query(&mut state, "'portal");
    assert_eq!(state.trigger_kind, "marks");
    assert_eq!(state.items.len(), 1);
    assert_eq!(state.items[0].id, "spark-marks:slot:w");

    // Backspace in `mark_mode == "jump"` deletes selected mark and refreshes chips.
    state.vim_normal = true;
    drop(state.mark_key("'".into()));
    assert_eq!(state.items.len(), 2);
    assert_eq!(state.mark_chips.len(), 2);
    drop(state.mark_key("Backspace".into()));
    assert_eq!(state.status_toast, "Removed mark 'a");
    assert_eq!(state.items.len(), 1);
    assert_eq!(state.items[0].id, "spark-marks:slot:w");
    assert_eq!(state.mark_chips.len(), 1);
    assert_eq!(state.mark_chips[0].slot, "w");

    state.delete_mark_slot("w".into());
    assert!(state.mark_chips.is_empty());
    assert!(rb::list_marks().is_empty());
}

#[test]
fn action_drawer_includes_pin_and_remove_mark_actions() {
    let _guard = rb::launcher_test_guard();
    let _marks = rb::ClearMarksGuard::new();
    let dir = TestTemp::new("spark-mark-drawer");
    let file = dir.path().join("guide.md");
    std::fs::write(&file, b"guide").unwrap();

    let item = path_item("guide", "guide.md", "file", &file.display().to_string(), "");
    let mut calc = footer_item("calc", "calc", "copy_text", "", false, false, "9");
    calc.title = "9".to_string();

    let mut state = State::default();
    state.apply_search_snapshot(footer_snapshot(vec![item, calc]));
    state.open_action_drawer();

    let pin_idx = state
        .drawer_actions
        .iter()
        .position(|row| row.label == "Pin to Mark (m + a-z)")
        .expect("pinnable item should expose Pin to Mark drawer action");
    assert!(
        !state
            .drawer_actions
            .iter()
            .any(|row| row.kind == "mark-remove")
    );

    drop(state.activate_drawer_index(pin_idx));
    assert!(!state.show_action_drawer);
    assert_eq!(state.mark_mode, "set");
    drop(state.mark_key("p".into()));
    assert_eq!(state.mark_chips.len(), 1);
    assert_eq!(state.mark_chips[0].slot, "p");

    state.open_action_drawer();
    let remove_idx = state
        .drawer_actions
        .iter()
        .position(|row| row.label == "Remove Mark 'p")
        .expect("already pinned item should expose Remove Mark drawer action");
    drop(state.activate_drawer_index(remove_idx));
    assert!(state.mark_chips.is_empty());
    assert_eq!(state.status_toast, "Removed mark 'p");

    state.selected_index = 1;
    state.sync_selection();
    state.open_action_drawer();
    assert!(
        !state
            .drawer_actions
            .iter()
            .any(|row| row.kind == "mark-pin")
    );
}
