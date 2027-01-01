#![cfg(test)]
use super::super::*;
use super::tests_support::*;

#[test]
fn action_drawer_filters_rows_and_escape_closes_only_the_drawer() {
    let _guard = crate::runtime_bridge::launcher_test_guard();
    crate::runtime_bridge::install();
    let dir = TestTemp::new("spark-drawer-dir");
    let mut item = footer_item(
        "folder",
        "folder",
        "open_path",
        &dir.path().display().to_string(),
        true,
        true,
        "",
    );
    item.secondary_actions = vec![secondary_snapshot("copy", "Copy Path", "", "copy")];
    let mut state = State::default();
    state.apply_search_snapshot(footer_snapshot(vec![item]));
    state.open_action_drawer();
    assert!(state.drawer_actions.len() >= 2);
    assert!(
        state
            .drawer_actions
            .iter()
            .any(|row| row.label == "Copy Path")
    );
    assert!(
        state
            .drawer_actions
            .iter()
            .any(|row| row.label.to_ascii_lowercase().contains("search"))
    );
    state.set_action_drawer_query("copy".to_string());
    assert_eq!(state.drawer_actions.len(), 1);
    assert_eq!(state.drawer_actions[0].label, "Copy Path");
    assert_eq!(state.drawer_actions[0].kind, "secondary");
    assert_eq!(state.drawer_actions[0].hint, "1");
    state.show_cheatsheet = true;
    state.vim_mode = true;
    state.vim_normal = false;
    assert!(!state.action_drawer_normal);
    drop(state.handle_escape());
    assert!(state.show_action_drawer);
    assert!(state.action_drawer_normal);
    assert!(state.show_cheatsheet);
    drop(state.handle_escape());
    assert!(!state.show_action_drawer);
    assert!(!state.action_drawer_normal);
    assert!(state.show_cheatsheet);
    assert!(!state.vim_normal);

    state.vim_normal = true;
    state.do_drawer_mode("open".to_string());
    assert!(state.show_action_drawer);
    assert!(state.action_drawer_normal);
    assert!(state.drawer_actions.len() >= 2);
    state.do_move_drawer(10_000);
    assert_eq!(state.action_drawer_index, state.drawer_actions.len() - 1);
    state.do_move_drawer(-10_000);
    assert_eq!(state.action_drawer_index, 0);
    drop(state.handle_escape());
    assert!(!state.show_action_drawer);
    assert!(state.vim_normal);
}

#[test]
fn drawer_handles_empty_filter_and_non_vim_escape() {
    let mut state = State {
        vim_mode: false,
        show_cheatsheet: true,
        ..State::default()
    };
    state.apply_search_snapshot(footer_snapshot(vec![footer_item(
        "f",
        "file",
        "open_path",
        "/tmp/a.txt",
        true,
        true,
        "",
    )]));
    state.open_action_drawer();
    state.set_action_drawer_query("zzz-no-match".to_string());
    assert!(state.drawer_actions.is_empty());
    assert_eq!(state.action_drawer_index, 0);
    state.do_move_drawer(5);
    assert_eq!(state.action_drawer_index, 0);
    state.do_drawer_mode("normal".to_string());
    assert!(!state.action_drawer_normal);
    drop(state.handle_escape());
    assert!(!state.show_action_drawer);
    assert!(state.show_cheatsheet);
}

#[test]
fn live_grep_selection_auto_opens_highlighted_file_preview() {
    let _guard = crate::runtime_bridge::launcher_test_guard();
    crate::runtime_bridge::install();
    let dir = TestTemp::new("spark-grep-preview");
    let file = dir.path().join("demo.rs");
    std::fs::write(
        &file,
        "fn alpha() {}\nfn beta() {\n    let target = NeedleValue;\n}\n",
    )
    .unwrap();
    let abs = file.display().to_string();
    let mut item = footer_item("plugin", "search", "open_path", &abs, true, true, "");
    item.id = format!("live-grep:{abs}:3:18");
    item.title = "demo.rs:3".to_string();
    let mut snap = footer_snapshot(vec![item]);
    snap.query = "rg Needle".to_string();
    snap.trigger_kind = "live-grep".to_string();
    snap.trigger_keyword = "rg".to_string();
    let mut state = State::default();
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let preview = rt.block_on(state.apply_search_results(snap));
    assert!(
        !preview.stale,
        "grep preview was cancelled or failed to load"
    );
    state.apply_preview(preview);
    assert!(state.preview_open);
    assert!(!state.preview_loading);
    assert_eq!(state.preview_kind, "grep");
    assert_eq!(state.preview_name, "demo.rs:3");
    assert_eq!(state.preview_language, "rust");
    assert_eq!(state.preview_summary, "Line 3 · 4 lines");
    assert_eq!(state.preview_grep_lines.len(), 4);
    let hits: Vec<_> = state
        .preview_grep_lines
        .iter()
        .filter(|line| line.is_match)
        .collect();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].line_no, "3");
    assert_eq!(
        hits[0].before,
        "\u{00A0}\u{00A0}\u{00A0}\u{00A0}let target = "
    );
    assert_eq!(hits[0].matched, "Needle");
    assert_eq!(hits[0].after, "Value;");
}
