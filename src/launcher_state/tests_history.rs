use super::super::State;
use super::history_format::current_unix_ms;
use super::tests_support::{footer_item, footer_snapshot, poll_search};
use crate::runtime_bridge as rb;

fn apply_query(state: &mut State, raw: &str) {
    let snap = poll_search(state.set_query(raw.to_string()));
    if !snap.stale {
        state.apply_search_snapshot(snap);
    }
}

#[test]
fn ctrl_r_overlay_supports_cadence_fuzzy_spans_tab_edit_enter_exec_delete_and_esc_restore() {
    let _lock = rb::launcher_test_guard();
    let _runtime = rb::install();
    let _hist = rb::ClearQueryHistoryGuard::new();

    let base_ms = current_unix_ms();
    rb::record_query_history_at_for_test("=12*12", None, base_ms - 5 * 60_000)
        .expect("record calc");
    rb::record_query_history_at_for_test("gg rust async", Some("google"), base_ms - 2 * 60_000)
        .expect("record google");
    rb::record_query_history_at_for_test("f 架构设计.md", Some("files"), base_ms - 5_000)
        .expect("record cjk");

    let mut state = State::default();
    apply_query(&mut state, "cb unsent-draft");
    let items = vec![
        footer_item("clip-0", "clipboard", "paste_text", "", false, false, ""),
        footer_item("clip-1", "clipboard", "paste_text", "", false, false, ""),
    ];
    let mut pre_snap = footer_snapshot(items);
    pre_snap.query = "cb unsent-draft".to_string();
    pre_snap.trigger_kind = "clipboard".to_string();
    pre_snap.trigger_label = "Clipboard".to_string();
    pre_snap.trigger_keyword = "cb".to_string();
    pre_snap.status_hint = "2 clipboard items".to_string();
    state.apply_search_snapshot(pre_snap);
    state.selected_index = 1;
    state.preview_open = true;
    state.sync_selection();

    assert!(poll_search(state.history_action("open".to_string())).stale);
    assert!(state.show_history_overlay && state.ghost_suffix.is_empty());
    assert_eq!(state.history_entries.len(), 3);
    assert_eq!(
        (
            state.history_entries[0].query.as_str(),
            state.history_entries[0].trigger_badge.as_str(),
            state.history_entries[0].trigger_tone.as_str(),
            state.history_entries[0].relative_time.as_str(),
        ),
        ("f 架构设计.md", "Files", "orange", "just now")
    );
    assert_eq!(
        (
            state.history_entries[1].query.as_str(),
            state.history_entries[1].trigger_badge.as_str(),
            state.history_entries[1].trigger_tone.as_str(),
            state.history_entries[1].relative_time.as_str(),
        ),
        ("gg rust async", "Google", "blue", "2m ago")
    );
    assert_eq!(
        (
            state.history_entries[2].query.as_str(),
            state.history_entries[2].trigger_badge.as_str(),
            state.history_entries[2].trigger_tone.as_str(),
            state.history_entries[2].relative_time.as_str(),
            state.history_entries[2].frequency_label.as_str(),
        ),
        ("=12*12", "", "", "5m ago", "")
    );

    assert_eq!(state.history_selected_index, 0);
    for (cmd, expected) in [
        ("overlay-prev", 0),
        ("open", 1),
        ("overlay-next", 2),
        ("overlay-next", 2),
        ("open", 0),
        ("select:1", 1),
        ("select:99", 1),
    ] {
        drop(state.history_action(cmd.to_string()));
        assert_eq!(state.history_selected_index, expected);
    }

    // Fuzzy filtering produces exact UTF-8 highlight spans for CJK queries.
    state.set_history_query("设计".to_string());
    assert_eq!(state.history_entries.len(), 1);
    let cjk_entry = &state.history_entries[0];
    let joined: String = cjk_entry.segments.iter().map(|s| s.text.as_str()).collect();
    let matched: String = cjk_entry
        .segments
        .iter()
        .filter(|s| s.is_match)
        .map(|s| s.text.as_str())
        .collect();
    assert_eq!(joined, "f 架构设计.md");
    assert_eq!(matched, "设计");

    // Empty-filter Enter cancels cleanly and restores exact pre-Ctrl+R draft & selection.
    state.set_history_query("zzz-no-match".to_string());
    assert!(state.history_entries.is_empty());
    assert!(poll_search(state.history_action("overlay-enter".to_string())).stale);
    assert!(!state.show_history_overlay);
    assert_eq!(state.query, "cb unsent-draft");
    assert_eq!(state.query_input, "unsent-draft");
    assert_eq!(state.trigger_kind, "clipboard");
    assert_eq!(state.selected_index, 1);
    assert!(state.preview_open);
    assert_eq!(state.status_toast, "2 clipboard items");

    // Reopen and press Esc: also restores exact pre-Ctrl+R draft state.
    drop(state.history_action("open".to_string()));
    assert!(state.show_history_overlay);
    assert!(poll_search(state.handle_escape()).stale);
    assert!(!state.show_history_overlay);
    assert_eq!(state.query, "cb unsent-draft");
    assert_eq!(state.selected_index, 1);

    // Reopen, filter to "rust", and press Tab ("overlay-tab"): fills for editing without bumping use_count.
    drop(state.history_action("open".to_string()));
    state.set_history_query("rust".to_string());
    let tab_snap = poll_search(state.history_action("overlay-tab".to_string()));
    if !tab_snap.stale {
        state.apply_search_snapshot(tab_snap);
    }
    assert!(!state.show_history_overlay);
    assert_eq!(state.query, "gg rust async");
    assert_eq!(state.trigger_kind, "google");
    assert_eq!(state.query_input, "rust async");
    assert_eq!(
        rb::search_query_history("gg rust async", 5)[0]
            .entry
            .use_count,
        1
    );

    // Reopen, select "=12*12", and press Enter ("overlay-enter"): executes Tier-1 calc & bumps use_count.
    drop(state.history_action("open".to_string()));
    state.set_history_query("12*12".to_string());
    let enter_snap = poll_search(state.history_action("overlay-enter".to_string()));
    if !enter_snap.stale {
        state.apply_search_snapshot(enter_snap);
    }
    assert!(!state.show_history_overlay);
    assert_eq!(state.query, "=12*12");
    assert_eq!(
        state.items.first().map(|item| item.title.as_str()),
        Some("144")
    );
    assert_eq!(rb::search_query_history("=12*12", 5)[0].entry.use_count, 2);

    // Reopen: "=12*12" now shows frequency badge "×2"; delete removes entries cleanly.
    drop(state.history_action("open".to_string()));
    assert_eq!(state.history_entries[0].query, "=12*12");
    assert_eq!(state.history_entries[0].frequency_label, "×2");
    drop(state.history_action("overlay-delete".to_string()));
    assert_eq!(state.history_entries.len(), 2);
    assert!(state.history_entries.iter().all(|e| e.query != "=12*12"));

    let last_id = state.history_entries[1].id.clone();
    state.history_selected_index = 1;
    drop(state.history_action(format!("{last_id}:delete")));
    assert_eq!(state.history_entries.len(), 1);
    assert_eq!(state.history_selected_index, 0);
    assert_eq!(rb::query_history_count(), 1);
}

#[test]
fn alt_up_down_cycles_mru_and_prefix_matches_preserving_unsent_draft_and_vim_normal_guard() {
    let _lock = rb::launcher_test_guard();
    let _runtime = rb::install();
    let _hist = rb::ClearQueryHistoryGuard::new();

    let base_ms = current_unix_ms();
    rb::record_query_history_at_for_test("gg rust serde", Some("google"), base_ms - 30_000)
        .expect("record serde");
    rb::record_query_history_at_for_test("=40+2", None, base_ms - 20_000).expect("record calc");
    rb::record_query_history_at_for_test("gg rust tokio", Some("google"), base_ms - 10_000)
        .expect("record tokio");

    let mut state = State::default();
    let s1 = poll_search(state.history_action("prev".to_string()));
    state.apply_search_snapshot(s1);
    assert_eq!(state.query, "gg rust tokio");
    assert_eq!(state.trigger_kind, "google");

    let s2 = poll_search(state.history_action("prev".to_string()));
    state.apply_search_snapshot(s2);
    assert_eq!(state.query, "=40+2");

    let s3 = poll_search(state.history_action("prev".to_string()));
    state.apply_search_snapshot(s3);
    assert_eq!(state.query, "gg rust serde");

    let n1 = poll_search(state.history_action("next".to_string()));
    state.apply_search_snapshot(n1);
    assert_eq!(state.query, "=40+2");
    let n2 = poll_search(state.history_action("next".to_string()));
    state.apply_search_snapshot(n2);
    assert_eq!(state.query, "gg rust tokio");
    let restored_empty = poll_search(state.history_action("next".to_string()));
    state.apply_search_snapshot(restored_empty);
    assert!(state.query.is_empty());
    assert_eq!(state.trigger_kind, "none");

    // Typed prefix filters cycling to matching entries and restores exact unsent draft.
    apply_query(&mut state, "gg ru");
    assert_eq!(state.trigger_kind, "google");
    assert_eq!(state.query_input, "ru");

    let p1 = poll_search(state.history_action("prev".to_string()));
    state.apply_search_snapshot(p1);
    assert_eq!(state.query, "gg rust tokio");

    let p2 = poll_search(state.history_action("prev".to_string()));
    state.apply_search_snapshot(p2);
    assert_eq!(state.query, "gg rust serde");

    let back1 = poll_search(state.history_action("next".to_string()));
    state.apply_search_snapshot(back1);
    assert_eq!(state.query, "gg rust tokio");

    let restored_draft = poll_search(state.history_action("next".to_string()));
    state.apply_search_snapshot(restored_draft);
    assert_eq!(state.query, "gg ru");
    assert_eq!(state.trigger_kind, "google");
    assert_eq!(state.query_input, "ru");

    // Vim Normal mode ignores history cycling so Alt+Up/Down stay bound to preview scrolling.
    state.vim_mode = true;
    state.vim_normal = true;
    assert!(poll_search(state.history_action("prev".to_string())).stale);
    assert_eq!(state.query, "gg ru");
}
