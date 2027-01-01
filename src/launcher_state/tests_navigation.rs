#![cfg(test)]
use super::super::*;
use super::tests_support::*;
use super::*;

#[test]
fn escape_priority_is_cheatsheet_then_onboarding_then_normal_then_hide() {
    let _guard = crate::runtime_bridge::launcher_test_guard();
    let mut state = State {
        show_cheatsheet: true,
        show_onboarding: true,
        vim_normal: true,
        vim_mode: true,
        ..State::default()
    };
    drop(state.handle_escape());
    assert!(!state.show_cheatsheet);
    assert!(state.show_onboarding);
    assert!(state.vim_normal);

    drop(state.handle_escape());
    assert!(!state.show_onboarding);
    assert!(state.vim_normal);

    state.vim_normal = false;
    state.visible_first_index = 4;
    drop(state.handle_escape());
    assert!(state.vim_normal);
    assert_eq!(state.visible_first_index, 4);

    drop(state.handle_escape());
    assert!(!state.vim_normal);
    assert!(!crate::runtime_bridge::launcher_is_visible());

    state.vim_mode = false;
    state.vim_normal = false;
    state.show_onboarding = true;
    drop(state.handle_escape());
    assert!(!state.show_onboarding);
    assert!(!state.vim_normal);
    drop(state.handle_escape());
    assert!(!state.vim_normal);
    assert!(!crate::runtime_bridge::launcher_is_visible());
}

#[test]
fn refresh_summon_returns_to_insert_and_closes_the_cheatsheet() {
    let _guard = crate::runtime_bridge::launcher_test_guard();
    crate::runtime_bridge::stage_plain_summon_for_test();
    let mut state = State {
        vim_normal: true,
        show_cheatsheet: true,
        ..State::default()
    };
    let future = state.refresh_summon();
    assert!(!state.vim_normal);
    assert!(!state.show_cheatsheet);
    drop(future);
}

#[test]
fn locale_event_updates_the_launcher_language() {
    let _guard = crate::runtime_bridge::launcher_test_guard();
    let mut state = State::default();
    state.apply_locale("zh-CN".to_string());
    assert_eq!(state.effective_locale, "zh-CN");
    state.apply_locale("en".to_string());
    assert_eq!(state.effective_locale, "en");
    state.open_settings();
    assert!(!state.show_onboarding);
}

#[test]
fn visible_digits_jump_relative_to_the_first_visible_row() {
    let mut state = numbered_state(12);
    state.visible_first_index = 2;
    drop(state.jump_visible_digit(1));
    assert_eq!(state.selected_index, 2);
    drop(state.jump_visible_digit(9));
    assert_eq!(state.selected_index, 10);
    drop(state.jump_visible_digit(9));
    assert_eq!(state.selected_index, 10);
    state.visible_first_index = 8;
    drop(state.jump_visible_digit(9));
    assert_eq!(state.selected_index, 10);
    assert_eq!(
        state.internal.leap_actions.len(),
        state.selected_actions.len()
    );
}

#[test]
fn vim_navigation_and_jump_list_walk_backward_and_forward() {
    let mut state = numbered_state(6);
    drop(state.jump_visible_digit(1));
    assert_eq!(state.selected_index, 0);
    state.visible_first_index = 0;
    drop(state.jump_visible_digit(4));
    assert_eq!(state.selected_index, 3);
    drop(state.jump_first());
    assert_eq!(state.selected_index, 0);
    drop(state.jump_last());
    assert_eq!(state.selected_index, 5);
    drop(state.jump_history(-1));
    assert_eq!(state.selected_index, 0);
    drop(state.jump_history(-1));
    assert_eq!(state.selected_index, 3);
    drop(state.jump_history(1));
    assert_eq!(state.selected_index, 0);
    drop(state.jump_history(1));
    assert_eq!(state.selected_index, 5);
    drop(state.move_down());
    assert_eq!(state.selected_index, 5);
    state.selected_index = 2;
    state.sync_selection();
    drop(state.move_down());
    assert_eq!(state.selected_index, 3);
    drop(state.move_up());
    assert_eq!(state.selected_index, 2);
}

#[test]
fn directory_drill_is_a_jump_list_entry() {
    let _guard = crate::runtime_bridge::launcher_test_guard();
    let mut state = State {
        query: "/tmp/".to_string(),
        trigger_kind: "files".to_string(),
        ..State::default()
    };
    state.apply_search_snapshot({
        let mut snapshot = footer_snapshot(vec![footer_item(
            "docs",
            "folder",
            "open_path",
            "/tmp/docs",
            true,
            true,
            "/tmp/docs/",
        )]);
        snapshot.query = "/tmp/".to_string();
        snapshot.trigger_kind = "files".to_string();
        snapshot.trigger_keyword = "/".to_string();
        snapshot
    });
    let future = state.drill_into_selected();
    assert_eq!(state.query, "/tmp/docs/");
    drop(future);
    let back = state.jump_history(-1);
    assert_eq!(state.query, "/tmp/");
    drop(back);
    let forward = state.jump_history(1);
    assert_eq!(state.query, "/tmp/docs/");
    drop(forward);
}

#[test]
fn paging_reanchors_leap_badges_when_geometry_is_absent() {
    let mut state = numbered_state(20);
    drop(state.page_move(FULL_PAGE_ROWS as i32));
    assert_eq!(state.selected_index, FULL_PAGE_ROWS);
    assert_eq!(state.visible_first_index, FULL_PAGE_ROWS);
    drop(state.page_move(HALF_PAGE_ROWS as i32));
    assert_eq!(state.selected_index, FULL_PAGE_ROWS + HALF_PAGE_ROWS);
    assert_eq!(state.visible_first_index, state.selected_index);
    drop(state.page_move(-(FULL_PAGE_ROWS as i32)));
    assert_eq!(state.selected_index, HALF_PAGE_ROWS);
    drop(state.page_move(-(FULL_PAGE_ROWS as i32)));
    assert_eq!(state.selected_index, 0);
    assert_eq!(state.visible_first_index, 0);
    drop(state.jump_last());
    drop(state.page_move(-(HALF_PAGE_ROWS as i32)));
    assert_eq!(state.selected_index, 19 - HALF_PAGE_ROWS);
}

#[test]
fn disabling_vim_mode_makes_escape_hide_instead_of_entering_normal() {
    let _guard = crate::runtime_bridge::launcher_test_guard();
    let mut state = State {
        vim_mode: true,
        ..State::default()
    };
    state.toggle_vim_mode();
    assert!(!state.vim_mode);
    assert!(!crate::runtime_bridge::load_vim_mode());
    state.vim_normal = true;
    state.show_cheatsheet = true;
    state.toggle_vim_mode();
    assert!(state.vim_mode);
    assert!(!state.vim_normal);
    assert!(!state.show_cheatsheet);
    state.toggle_vim_mode();
    assert!(!state.vim_mode);
    drop(state.handle_escape());
    assert!(!state.vim_normal);
    assert!(!crate::runtime_bridge::launcher_is_visible());
    state.toggle_vim_mode();
}

#[test]
fn normal_mode_ignores_query_edits_until_insert() {
    let _guard = crate::runtime_bridge::launcher_test_guard();
    let mut state = State {
        query: "hello".to_string(),
        query_input: "hello".to_string(),
        vim_normal: true,
        ..State::default()
    };
    drop(state.set_query("mutated".to_string()));
    drop(state.set_query_input("typed".to_string()));
    assert_eq!(state.query, "hello");
    assert_eq!(state.query_input, "hello");
    state.enter_insert();
    assert!(!state.vim_normal);
    drop(state.set_query("world".to_string()));
    assert_eq!(state.query, "world");
    assert!(!state.vim_normal);
}
