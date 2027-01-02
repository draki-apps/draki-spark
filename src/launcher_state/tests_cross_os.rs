use super::super::preview_sync::quick_look_supported_on_os;
use super::*;

#[test]
fn default_vim_mode_is_false_and_vim_opt_in_still_works() {
    let _guard = crate::runtime_bridge::launcher_test_guard();
    let mut state = State::default();
    assert!(!state.vim_mode, "vim_mode must default to false (opt-in)");
    assert!(!state.vim_normal);

    crate::runtime_bridge::show_launcher();
    drop(state.handle_escape());
    assert!(!state.vim_normal);
    assert!(!crate::runtime_bridge::launcher_is_visible());

    // Opt-in Vim mode enters Normal mode on Escape, jumps via digits, and opens Drawer in Normal.
    let mut vim_state = numbered_state(5);
    vim_state.vim_mode = true;
    crate::runtime_bridge::show_launcher();
    drop(vim_state.handle_escape());
    assert!(vim_state.vim_normal);
    assert!(crate::runtime_bridge::launcher_is_visible());

    drop(vim_state.jump_visible_digit(3));
    assert_eq!(vim_state.selected_index, 2);

    vim_state.do_drawer_mode("toggle".to_string());
    assert!(vim_state.show_action_drawer);
    assert!(vim_state.action_drawer_normal);
    vim_state.do_drawer_mode("toggle".to_string());
    assert!(!vim_state.show_action_drawer);

    vim_state.enter_insert();
    assert!(!vim_state.vim_normal);
}

#[test]
fn non_vim_tiered_escape_walks_overlay_preview_query_and_hide() {
    let _guard = crate::runtime_bridge::launcher_test_guard();
    let _vis = crate::runtime_bridge::LauncherVisibilityGuard::set(true);
    crate::runtime_bridge::install();
    crate::runtime_bridge::show_launcher();

    let mut state = State::default();
    assert!(!state.vim_mode);

    let snap = poll_search(state.set_query("cb hello".to_string()));
    state.apply_search_snapshot(snap);
    assert_eq!(state.trigger_kind, "clipboard");
    assert_eq!(state.query, "cb hello");
    assert_eq!(state.query_input, "hello");

    state.preview_open = true;
    state.preview_path = "/tmp/clip.png".to_string();
    state.open_action_drawer();
    assert!(state.show_action_drawer);

    // Tier 1: close overlay / Action Drawer first.
    assert!(poll_search(state.handle_escape()).stale);
    assert!(!state.show_action_drawer);
    assert!(state.preview_open);
    assert_eq!(state.query, "cb hello");
    assert!(crate::runtime_bridge::launcher_is_visible());

    // Tier 2: close open preview pane while preserving query and window visibility.
    assert!(poll_search(state.handle_escape()).stale);
    assert!(!state.preview_open);
    assert_eq!(state.query, "cb hello");
    assert!(crate::runtime_bridge::launcher_is_visible());

    // Tier 3: clear non-empty query / exit active trigger back to root.
    let cleared = poll_search(state.handle_escape());
    assert!(!cleared.stale);
    state.apply_search_snapshot(cleared);
    assert!(state.query.is_empty());
    assert!(state.query_input.is_empty());
    assert_eq!(state.trigger_kind, "none");
    assert!(crate::runtime_bridge::launcher_is_visible());

    // Tier 4: hide launcher window once at root with no overlay or preview.
    assert!(poll_search(state.handle_escape()).stale);
    assert!(!crate::runtime_bridge::launcher_is_visible());

    // Active collapsed trigger with empty query_input (`cb `) also exits trigger before hiding.
    crate::runtime_bridge::show_launcher();
    let cb_only = poll_search(state.set_query("cb ".to_string()));
    drop(state.do_apply_search_results(cb_only));
    assert_eq!(state.trigger_kind, "clipboard");
    assert!(state.query_input.is_empty());

    let root = poll_search(state.handle_escape());
    assert!(!root.stale);
    drop(state.do_apply_search_results(root));
    assert_eq!(state.trigger_kind, "none");
    assert!(state.query.is_empty());
    assert!(crate::runtime_bridge::launcher_is_visible());

    let hide = poll_search(state.handle_escape());
    drop(state.do_apply_search_results(hide));
    assert!(!crate::runtime_bridge::launcher_is_visible());

    // Auto-preview triggers (`files` / `live-grep`) must NOT re-open preview on stale Escape callback.
    crate::runtime_bridge::show_launcher();
    let files_snap = crate::runtime_bridge::SearchSnapshot {
        stale: false,
        generation: 0,
        query: "~/".to_string(),
        trigger_kind: "files".to_string(),
        trigger_label: "Files".to_string(),
        trigger_keyword: "~".to_string(),
        trigger_placeholder: "Browse files".to_string(),
        trigger_icon_key: "folder".to_string(),
        trigger_tone: "orange".to_string(),
        items: vec![footer_item(
            "file-1",
            "file",
            "open_path",
            "/tmp/readme.md",
            true,
            true,
            "",
        )],
        status_hint: "1 items".to_string(),
        select_path: None,
        buffer_count: 0,
    };
    drop(state.do_apply_search_results(files_snap));
    assert_eq!(state.trigger_kind, "files");
    assert!(state.preview_open);
    state.open_action_drawer();

    // Tier 1: close Action Drawer; preview stays open.
    let esc1 = poll_search(state.handle_escape());
    drop(state.do_apply_search_results(esc1));
    assert!(!state.show_action_drawer);
    assert!(state.preview_open);

    // Tier 2: close Preview Pane; both stale and outdated-generation callbacks keep preview closed.
    let esc2 = poll_search(state.handle_escape());
    drop(state.do_apply_search_results(esc2));
    assert!(
        !state.preview_open,
        "Esc #2 must keep preview closed on files browse"
    );
    let mut outdated = crate::runtime_bridge::SearchSnapshot::stale();
    outdated.stale = false;
    outdated.generation = u64::MAX;
    drop(state.do_apply_search_results(outdated));
    assert!(
        !state.preview_open,
        "Outdated search snapshot must not re-open closed preview"
    );
    assert_eq!(state.trigger_kind, "files");

    // Tier 3: clear `~/` back to root.
    let esc3 = poll_search(state.handle_escape());
    drop(state.do_apply_search_results(esc3));
    assert_eq!(state.trigger_kind, "none");
    assert!(state.query.is_empty());
    assert!(crate::runtime_bridge::launcher_is_visible());

    // Tier 4: hide launcher window.
    let esc4 = poll_search(state.handle_escape());
    drop(state.do_apply_search_results(esc4));
    assert!(!crate::runtime_bridge::launcher_is_visible());
}

#[test]
fn clear_button_buffered_pill_and_open_clipboard_exit_vim_normal() {
    let _guard = crate::runtime_bridge::launcher_test_guard();
    crate::runtime_bridge::install();

    let mut state = State {
        vim_mode: true,
        vim_normal: true,
        query: "notes".to_string(),
        query_input: "notes".to_string(),
        ..State::default()
    };

    // Regular freeform query edits stay blocked in vim_normal.
    assert!(poll_search(state.set_query("blocked".to_string())).stale);
    assert!(state.vim_normal);
    assert_eq!(state.query, "notes");

    // Clear (`X`) on plain query (`set_query("")`) exits vim_normal and clears query.
    let cleared = poll_search(state.set_query(String::new()));
    assert!(!cleared.stale);
    assert!(!state.vim_normal);
    assert!(state.query.is_empty());

    // Buffered pill (`set_query("buf ")`) exits vim_normal and enters Buffer trigger.
    state.vim_normal = true;
    let buf = poll_search(state.set_query("buf ".to_string()));
    assert!(!buf.stale);
    state.apply_search_snapshot(buf);
    assert!(!state.vim_normal);
    assert_eq!(state.trigger_kind, "buffer");

    // Clear (`X`) on active trigger (`leave_trigger(true)`) exits vim_normal and clears trigger.
    let gg = poll_search(state.set_query("gg rust".to_string()));
    state.apply_search_snapshot(gg);
    assert_eq!(state.trigger_kind, "google");
    state.vim_normal = true;
    let left = poll_search(state.leave_trigger(true));
    assert!(!left.stale);
    state.apply_search_snapshot(left);
    assert!(!state.vim_normal);
    assert_eq!(state.trigger_kind, "none");
    assert_eq!(state.query, "rust");

    // `open_clipboard()` exits vim_normal and opens `cb `.
    state.vim_normal = true;
    let clip = poll_search(state.open_clipboard());
    assert!(!clip.stale);
    state.apply_search_snapshot(clip);
    assert!(!state.vim_normal);
    assert_eq!(state.trigger_kind, "clipboard");
    assert_eq!(state.query, "cb ");
}

#[test]
fn cross_os_shortcuts_reveal_labels_preview_toggle_and_quick_look_gate() {
    assert_eq!(alt_slot_hint_for_os("macos", 1), "⌥1");
    assert_eq!(alt_slot_hint_for_os("windows", 1), "Alt+1");
    assert_eq!(alt_slot_hint_for_os("linux", 5), "Alt+5");

    assert_eq!(reveal_label_for_os("macos"), "Reveal in Finder");
    assert_eq!(reveal_label_for_os("windows"), "Reveal in File Explorer");
    assert_eq!(reveal_label_for_os("linux"), "Reveal in Files");

    assert_eq!(revealed_toast_for_os("macos"), "Revealed in Finder");
    assert_eq!(
        revealed_toast_for_os("windows"),
        "Revealed in File Explorer"
    );
    assert_eq!(revealed_toast_for_os("linux"), "Revealed in Files");

    assert_eq!(format_shortcut_for_os("macos", "⌘R"), "⌘R");
    assert_eq!(format_shortcut_for_os("windows", "⌘R"), "Ctrl+R");
    assert_eq!(format_shortcut_for_os("linux", "⇧⌘C"), "Ctrl+Shift+C");
    assert_eq!(format_shortcut_for_os("windows", "⌥⌘V"), "Ctrl+Alt+V");
    assert_eq!(format_shortcut_for_os("linux", "⌘,"), "Ctrl+,");

    let raw = vec![
        secondary_snapshot("reveal", "Reveal in Finder", "⌘R", "finder"),
        secondary_snapshot("copy-path", "Copy Path", "⇧⌘C", "copy"),
    ];
    let win = map_secondary_displays_for_os("windows", raw.clone());
    assert_eq!(win[0].label, "Reveal in File Explorer");
    assert_eq!(win[0].slot_hint, "Alt+1");
    assert_eq!(win[0].shortcut_hint, "Ctrl+R");
    assert_eq!(win[0].tooltip, "Reveal in File Explorer · Alt+1 · Ctrl+R");
    assert_eq!(win[1].slot_hint, "Alt+2");
    assert_eq!(win[1].shortcut_hint, "Ctrl+Shift+C");

    let linux = map_secondary_displays_for_os("linux", raw);
    assert_eq!(linux[0].label, "Reveal in Files");
    assert_eq!(linux[0].tooltip, "Reveal in Files · Alt+1 · Ctrl+R");

    assert!(quick_look_supported_on_os("macos", true, true));
    assert!(!quick_look_supported_on_os("windows", true, true));
    assert!(!quick_look_supported_on_os("linux", true, true));
    assert!(!quick_look_supported_on_os("macos", false, true));
    assert!(!quick_look_supported_on_os("macos", true, false));

    // Single-click preview guard + close-preview command + drawer shortcut hint payload.
    let mut state = State::default();
    let app = footer_item(
        "safari",
        "app",
        "open_path",
        "/Applications/Safari.app",
        true,
        true,
        "",
    );
    let mut file = footer_item(
        "notes",
        "file",
        "open_path",
        "/tmp/notes.txt",
        true,
        true,
        "",
    );
    file.secondary_actions = vec![secondary_snapshot(
        "reveal",
        "Reveal in Finder",
        "⌘R",
        "finder",
    )];
    state.apply_search_snapshot(footer_snapshot(vec![app, file]));

    // App row cannot open preview on single-click (`preview_selected`).
    assert!(!state.can_preview_right);
    drop(state.preview_selected());
    assert!(!state.preview_open);

    // File row opens preview on `preview_selected` and closes on `run_command("close-preview")`.
    drop(state.select_index(1));
    assert!(state.can_preview_right);
    drop(state.preview_selected());
    assert!(state.preview_open);
    state.run_command("close-preview".to_string());
    assert!(!state.preview_open);

    // Action Drawer carries OS-formatted shortcut hint on secondary actions.
    state.open_action_drawer();
    assert_eq!(
        state.drawer_actions[0].payload,
        format_shortcut_for_os(std::env::consts::OS, "⌘R")
    );
}
