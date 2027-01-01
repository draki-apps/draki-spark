#![cfg(test)]
use super::super::*;
use super::tests_support::*;
use super::*;

#[test]
fn space_collapses_keyword_and_backspace_restores_alias() {
    let google = query_chrome("gg ", "google", "Google", "gg", "Search Google", false);
    assert_eq!(google.input, "");
    assert_eq!(google.kind, "google");
    assert_eq!(google.keyword, "gg");

    let typed = query_chrome("gg rust", "google", "Google", "gg", "Search Google", false);
    assert_eq!(typed.input, "rust");
    assert_eq!(join_keyword(&typed.keyword, &typed.input), "gg rust");

    let bare = query_chrome("gg", "google", "Google", "gg", "Search Google", false);
    assert_eq!(bare.input, "gg");
    assert_eq!(bare.kind, "none");

    let restored = query_chrome("gg ", "google", "Google", "gg", "Search Google", true);
    assert_eq!(restored.input, "gg ");
    assert_eq!(restored.kind, "none");

    let duck = query_chrome(
        "ddg privacy",
        "duckduckgo",
        "DuckDuckGo",
        "ddg",
        "Search DuckDuckGo",
        false,
    );
    assert_eq!(duck.input, "privacy");
    assert_eq!(duck.kind, "duckduckgo");
}

#[test]
fn path_queries_stay_in_the_field() {
    let rooted = query_chrome("/", "files", "Files", "/", "Search files", false);
    assert_eq!(rooted.input, "/");
    assert_eq!(rooted.kind, "files");
    let home = query_chrome("~/", "files", "Files", "~", "Search files", false);
    assert_eq!(home.input, "~/");
    assert_eq!(home.kind, "files");
}

#[test]
fn selected_footer_follows_the_current_item() {
    let mut state = State::default();
    state.apply_search_snapshot(footer_snapshot(vec![
        footer_item(
            "app",
            "app",
            "open_path",
            "/Applications/Safari.app",
            true,
            true,
            "",
        ),
        footer_item(
            "file",
            "file",
            "open_path",
            "/tmp/notes.txt",
            true,
            true,
            "",
        ),
        footer_item(
            "dir",
            "folder",
            "open_path",
            "/tmp/Docs",
            true,
            true,
            "/tmp/Docs/",
        ),
        footer_item(
            "setting",
            "setting",
            "open_path",
            "/System/Library/PreferencePanes/Dock.prefPane",
            true,
            true,
            "",
        ),
        footer_item("web", "web", "open_url", "", false, false, ""),
        footer_item("calc", "calc", "copy_text", "", false, false, "4"),
        footer_item("clip", "clipboard", "paste_text", "", false, false, ""),
        footer_item(
            "trigger",
            "plugin",
            "complete_query",
            "",
            false,
            false,
            "gh ",
        ),
        footer_item("sys", "system", "run_system", "", false, false, ""),
        footer_item(
            "plugin",
            "plugin",
            "execute_plugin",
            "/Users/me/project",
            true,
            true,
            "",
        ),
        footer_item("link", "plugin", "open_url", "", false, false, ""),
    ]));

    assert_footer(&state, "app", "open_path", "Open App", true, false, true);
    assert!(!state.can_drill_right);

    drop(state.move_down());
    assert_footer(&state, "file", "open_path", "Open File", true, true, true);
    state.preview_open = true;
    state.preview_path = state.selected_path.clone();
    state.sync_nav_flags();
    assert!(state.selected_can_preview);
    assert!(!state.can_preview_right);
    state.preview_open = false;
    state.preview_path.clear();
    state.sync_nav_flags();
    assert!(state.can_preview_right);

    drop(state.move_down());
    assert_footer(
        &state,
        "folder",
        "open_path",
        "Open Folder",
        true,
        true,
        true,
    );
    assert!(!state.can_drill_right);

    drop(state.select_index(3));
    assert_footer(
        &state,
        "setting",
        "open_path",
        "Open Setting",
        false,
        false,
        false,
    );

    drop(state.select_index(4));
    assert_footer(&state, "web", "open_url", "Search", false, false, false);

    drop(state.move_down());
    assert_footer(
        &state,
        "calc",
        "copy_text",
        "Copy Result",
        false,
        false,
        false,
    );

    drop(state.move_down());
    assert_footer(
        &state,
        "clipboard",
        "paste_text",
        "Paste",
        false,
        false,
        false,
    );

    drop(state.move_down());
    assert_footer(
        &state,
        "plugin",
        "complete_query",
        "Open",
        false,
        false,
        false,
    );
    assert!(state.can_drill_right);
    assert!(state.query_input.is_empty());

    drop(state.move_down());
    assert_footer(&state, "system", "run_system", "Run", false, false, false);
    assert!(!state.can_drill_right);

    drop(state.move_down());
    assert_footer(&state, "plugin", "execute_plugin", "Run", true, false, true);

    drop(state.move_down());
    assert_footer(
        &state,
        "plugin",
        "open_url",
        "Open Link",
        false,
        false,
        false,
    );
    drop(state.move_down());
    assert_eq!(state.selected_primary_label, "Open Link");

    drop(state.move_up());
    assert_footer(&state, "plugin", "execute_plugin", "Run", true, false, true);

    drop(state.select_index(99));
    assert_eq!(state.selected_primary_label, "Run");

    drop(state.select_index(0));
    assert_footer(&state, "app", "open_path", "Open App", true, false, true);
    drop(state.move_up());
    assert_eq!(state.selected_index, 0);
    assert_eq!(state.selected_primary_label, "Open App");

    state.apply_search_snapshot(footer_snapshot(Vec::new()));
    assert!(state.items.is_empty());
    assert_eq!(state.selected_index, 0);
    assert!(state.selected_kind.is_empty());
    assert!(state.selected_path.is_empty());
    assert!(state.internal.selected_primary_action.is_empty());
    assert!(state.selected_primary_label.is_empty());
    assert!(!state.internal.selected_can_reveal);
    assert!(!state.selected_can_preview);
    assert!(!state.internal.selected_can_copy_path);
    assert!(!state.can_drill_right);
    assert!(!state.can_preview_right);
}

#[test]
fn apply_search_snapshot_reveals_the_finder_selection() {
    crate::results_scroll::clear_results_follow();
    let mut state = State::default();
    let mut snapshot = footer_snapshot(vec![
        footer_item("a", "file", "open_path", "/tmp/a.txt", true, true, ""),
        footer_item("b", "folder", "open_path", "/tmp/b", true, true, "/tmp/b/"),
        footer_item("c", "file", "open_path", "/tmp/c.txt", true, true, ""),
    ]);
    snapshot.select_path = Some("/tmp/c.txt/".to_string());
    snapshot.trigger_kind = "files".to_string();
    snapshot.trigger_keyword = "/".to_string();
    state.apply_search_snapshot(snapshot);
    assert_eq!(state.selected_index, 2);
    assert_eq!(state.selected_path, "/tmp/c.txt");
    assert_eq!(
        crate::results_scroll::take_results_follow(),
        Some(crate::results_scroll::ResultsFollow::Reveal(2))
    );
}

#[test]
fn refresh_summon_keeps_onboarding_open_for_a_plain_summon() {
    let _guard = crate::runtime_bridge::launcher_test_guard();
    crate::runtime_bridge::stage_plain_summon_for_test();
    let mut state = State {
        show_onboarding: true,
        query: "keep-me".to_string(),
        query_input: "keep-me".to_string(),
        ..State::default()
    };
    let future = state.refresh_summon();
    assert!(state.show_onboarding);
    assert_eq!(state.query, "keep-me");
    let snapshot = poll_search(future);
    assert!(snapshot.stale);
    assert!(state.show_onboarding);
    assert_eq!(state.query, "keep-me");
}

#[test]
fn explicit_trigger_refresh_closes_onboarding_and_beats_finder() {
    let _guard = crate::runtime_bridge::launcher_test_guard();
    crate::runtime_bridge::stage_explicit_summon_for_test("cb ");
    let mut state = State {
        show_onboarding: true,
        query: "keep-me".to_string(),
        ..State::default()
    };
    let future = state.refresh_summon();
    assert!(!state.show_onboarding);
    let mut snapshot = poll_search(future);
    // Parallel tests share one search generation. A summon that lost the race is stale
    // even though this explicit trigger is still the newest query on this task.
    for _ in 0..4 {
        if !snapshot.stale {
            break;
        }
        crate::runtime_bridge::stage_explicit_summon_for_test("cb ");
        snapshot = poll_search(state.refresh_summon());
    }
    assert!(!snapshot.stale);
    assert_eq!(snapshot.query, "cb ");
    assert!(snapshot.select_path.is_none());
}
