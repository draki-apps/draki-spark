#![cfg(test)]
use super::super::*;
use super::tests_support::*;
use super::*;

#[path = "tests_cross_os.rs"]
mod tests_cross_os;

#[test]
fn leap_letters_follow_the_selected_secondary_slots() {
    let _guard = crate::runtime_bridge::launcher_test_guard();
    let mut state = State::default();
    let mut notes = footer_item(
        "notes",
        "file",
        "open_path",
        "/tmp/notes.txt",
        true,
        true,
        "",
    );
    notes.secondary_actions = vec![
        secondary_snapshot("reveal", "Reveal in Finder", "⌘R", "finder"),
        secondary_snapshot("copy-path", "Copy Path", "⇧⌘C", "copy"),
        secondary_snapshot("copy-name", "Copy Name", "", "filename"),
    ];
    let mut other = footer_item("other", "plugin", "execute_plugin", "", false, false, "");
    other.secondary_actions = vec![secondary_snapshot("open", "Open Link", "", "folder")];
    state.apply_search_snapshot(footer_snapshot(vec![notes, other]));
    let slots: Vec<_> = state
        .internal
        .leap_actions
        .iter()
        .map(|action| {
            (
                action.letter.as_str(),
                action.action.as_str(),
                action.test_id.as_str(),
                action.label.as_str(),
            )
        })
        .collect();
    let expected_reveal = reveal_label_for_os(std::env::consts::OS);
    assert_eq!(
        slots,
        vec![
            ("A", "secondary", "spark-secondary-1", expected_reveal),
            ("S", "secondary", "spark-secondary-2", "Copy Path"),
            ("D", "secondary", "spark-secondary-3", "Copy Name"),
        ]
    );
    assert_eq!(
        state.selected_actions.len(),
        state.internal.leap_actions.len()
    );
    assert_eq!(state.selected_actions[0].letter, "A");
    assert_eq!(state.selected_actions[0].slot_hint, alt_slot_hint(1));
    assert_eq!(state.selected_actions[1].slot_hint, alt_slot_hint(2));
    assert_eq!(state.selected_actions[2].slot_hint, alt_slot_hint(3));
    assert_eq!(
        state.selected_actions[0].tooltip,
        format_secondary_tooltip_for_os(std::env::consts::OS, "Reveal in Finder", 1, "⌘R")
    );
    state.selected_index = 1;
    state.sync_selection();
    assert_eq!(state.internal.leap_actions.len(), 1);
    assert_eq!(state.internal.leap_actions[0].letter, "A");
    assert_eq!(state.internal.leap_actions[0].label, "Open Link");
    let future = state.activate_leap_action(0);
    drop(future);
}

#[test]
fn vim_space_toggles_preview_unless_the_row_has_a_control() {
    let _guard = crate::runtime_bridge::launcher_test_guard();
    let mut state = State::default();
    state.apply_search_snapshot(footer_snapshot(vec![footer_item(
        "notes",
        "file",
        "open_path",
        "/tmp/notes.txt",
        true,
        true,
        "",
    )]));
    let preview = state.vim_space();
    assert!(state.preview_open);
    drop(preview);

    let mut toggled = footer_item("dark", "setting", "execute_plugin", "", false, false, "");
    toggled.control_kind = "toggle".to_string();
    toggled.control_checked = true;
    state.apply_search_snapshot(footer_snapshot(vec![toggled]));
    assert_eq!(state.internal.selected_control_kind, "toggle");
    let action = state.vim_space();
    assert_eq!(state.status_toast, "Working…");
    assert!(!state.preview_open);
    drop(action);

    let mut choices = footer_item(
        "appearance",
        "setting",
        "execute_plugin",
        "",
        false,
        false,
        "",
    );
    choices.control_kind = "choices".to_string();
    choices.control_value = "light".to_string();
    choices.control_options = vec![
        crate::runtime_bridge::ControlChoiceSnapshot {
            value: "light".to_string(),
            label: "Light".to_string(),
        },
        crate::runtime_bridge::ControlChoiceSnapshot {
            value: "dark".to_string(),
            label: "Dark".to_string(),
        },
    ];
    state.apply_search_snapshot(footer_snapshot(vec![choices]));
    assert_eq!(
        next_control_value(&state.items[0].control_options, "light"),
        "dark"
    );
    assert_eq!(
        next_control_value(&state.items[0].control_options, "dark"),
        "light"
    );
}

#[test]
fn yank_uses_the_selected_item_not_the_open_preview_path() {
    let mut state = State::default();
    let mut web = footer_item("web", "web", "open_url", "", false, false, "");
    web.title = "Search".to_string();
    web.subtitle = "https://example.com/rust".to_string();
    let mut calc = footer_item("calc", "calc", "copy_text", "", false, false, "4");
    calc.title = "4".to_string();
    calc.subtitle = "2+2 = 4".to_string();
    let mut clip = footer_item(
        "clip",
        "clipboard",
        "paste_text",
        "/tmp/image.png",
        false,
        false,
        "",
    );
    clip.title = "Image".to_string();
    clip.preview_text = "Hello Spark".to_string();
    let mut snippet = footer_item("sig", "plugin", "paste_text", "", false, false, "");
    snippet.badge = "Snippet".to_string();
    snippet.icon_key = "snippet".to_string();
    snippet.preview_text = "snippet body".to_string();
    snippet.title = "Sig".to_string();
    state.apply_search_snapshot(footer_snapshot(vec![
        footer_item(
            "notes",
            "file",
            "open_path",
            "/tmp/notes.txt",
            true,
            true,
            "",
        ),
        web,
        calc,
        clip,
        snippet,
    ]));
    state.preview_open = true;
    state.preview_path = "/tmp/OTHER-PREVIEW".to_string();
    let file = state.selected_yank().unwrap();
    assert_eq!(file.text, "/tmp/notes.txt");
    assert_eq!(file.toast, "Copied path");
    state.selected_index = 1;
    state.sync_selection();
    let web = state.selected_yank().unwrap();
    assert_eq!(web.text, "https://example.com/rust");
    assert_eq!(web.toast, "Copied URL");
    state.selected_index = 2;
    state.sync_selection();
    let calc = state.selected_yank().unwrap();
    assert_eq!(calc.text, "4");
    assert_eq!(calc.toast, "Copied result");
    state.selected_index = 3;
    state.sync_selection();
    let clip = state.selected_yank().unwrap();
    assert_eq!(clip.text, "Hello Spark");
    assert_eq!(clip.toast, "Copied text");
    state.selected_index = 4;
    state.sync_selection();
    let snippet = state.selected_yank().unwrap();
    assert_eq!(snippet.text, "snippet body");
    assert_eq!(snippet.toast, "Copied text");
}

#[test]
fn snippet_fill_populates_preview_escape_and_submit() {
    let _guard = crate::runtime_bridge::launcher_test_guard();
    crate::runtime_bridge::show_launcher();
    let mut state = State::default();
    let body = "Hello ${1:Name} / ${2:Topic}";
    state.apply_action_feedback(snippet_fill_feedback(body));
    assert!(state.show_snippet_fill);
    assert_eq!(state.snippet_fill_name, "Greeting");
    assert_eq!(state.snippet_fill_count, 2);
    assert_eq!(state.snip_label_0, "Name");
    assert_eq!(state.snip_value_0, "Name");
    assert_eq!(state.snip_label_1, "Topic");
    assert_eq!(state.snip_value_1, "Topic");
    assert_eq!(state.snippet_fill_preview, "Hello Name / Topic");

    state.set_snip_0("Ada".to_string());
    assert_eq!(state.snippet_fill_preview, "Hello Ada / Topic");
    state.set_snip_1("Rust".to_string());
    assert_eq!(state.snippet_fill_preview, "Hello Ada / Rust");

    state.show_cheatsheet = true;
    drop(state.handle_escape());
    assert!(!state.show_snippet_fill);
    assert!(state.show_cheatsheet);
    assert!(crate::runtime_bridge::launcher_is_visible());
    assert!(state.snippet_fill_preview.is_empty());

    state.apply_action_feedback(snippet_fill_feedback(body));
    state.set_snip_0("Ada".to_string());
    state.set_snip_1("Rust".to_string());
    assert_eq!(state.snippet_fill_preview, "Hello Ada / Rust");
    state.submit_snippet_fill();
    assert!(!state.show_snippet_fill);
    assert_eq!(state.status_toast, "Copied snippet: Greeting");
    assert!(!crate::runtime_bridge::launcher_is_visible());
}

#[test]
fn vim_normal_h_l_and_right_pane_leap_navigate_directories_and_files() {
    let _guard = crate::runtime_bridge::launcher_test_guard();
    let mut state = State::default();
    let mut dir_snap = footer_snapshot(vec![footer_item(
        "crates",
        "folder",
        "open_path",
        "/tmp/demo/crates",
        true,
        true,
        "/tmp/demo/crates/",
    )]);
    dir_snap.query = "/tmp/demo/".to_string();
    dir_snap.trigger_kind = "files".to_string();
    dir_snap.trigger_keyword = "/".to_string();
    state.apply_search_snapshot(dir_snap);
    state.preview_open = true;
    state.preview_path = "/tmp/demo/crates".to_string();
    state.preview_kind = "directory".to_string();
    state.preview_entries = map_preview_entries(vec![
        crate::runtime_bridge::PreviewDirEntrySnapshot {
            name: "spark-core".to_string(),
            path: "/tmp/demo/crates/spark-core".to_string(),
            is_dir: true,
            meta: "Folder".to_string(),
        },
        crate::runtime_bridge::PreviewDirEntrySnapshot {
            name: "README.md".to_string(),
            path: "/tmp/demo/crates/README.md".to_string(),
            is_dir: false,
            meta: "1.2 KB".to_string(),
        },
    ]);
    state.sync_nav_flags();
    state.vim_normal = true;

    assert_eq!(state.preview_entries[0].leap_key, "T");
    assert_eq!(state.preview_entries[1].leap_key, "U");

    // `l` drills into the selected directory even while in Normal mode.
    assert!(state.can_drill_right);
    drop(state.expand_preview_or_drill());
    assert_eq!(state.query, "/tmp/demo/crates/");
    assert!(state.vim_normal);

    // `h` steps up to the parent directory while staying in Normal mode.
    drop(state.collapse_preview_or_parent());
    assert_eq!(state.query, "/tmp/demo/");
    assert!(state.vim_normal);

    // Right-pane Leap key `T` jumps straight into a child folder.
    drop(state.jump_preview_entry(0));
    assert_eq!(state.query, "/tmp/demo/crates/spark-core/");

    // Right-pane Leap key `U` jumps to the child file's parent and pins that file.
    drop(state.jump_preview_entry(1));
    assert_eq!(state.query, "/tmp/demo/crates/");
    assert_eq!(
        state.internal.pending_select_path,
        "/tmp/demo/crates/README.md"
    );
}
