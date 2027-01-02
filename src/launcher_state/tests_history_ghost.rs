use super::super::State;
use super::history_format::{
    build_history_segments, current_unix_ms, format_relative_history_time,
};
use super::tests_support::poll_search;
use crate::runtime_bridge as rb;

fn apply_query(state: &mut State, raw: &str) {
    let snap = poll_search(state.set_query(raw.to_string()));
    if !snap.stale {
        state.apply_search_snapshot(snap);
    }
}

#[test]
fn inline_ghost_autosuggest_ctrl_e_full_accept_and_alt_right_word_accept_work_across_triggers() {
    let _lock = rb::launcher_test_guard();
    let _runtime = rb::install();
    let _hist = rb::ClearQueryHistoryGuard::new();

    let base_ms = current_unix_ms();
    rb::record_query_history_at_for_test("=100+23", None, base_ms - 120_000).expect("record calc");
    // Frequent entry (3x, 60s ago) beats a newer 1x entry (10s ago) via non-underflowed freq_boost.
    for offset in [80_000, 70_000, 60_000] {
        rb::record_query_history_at_for_test(
            "gg rust async runtime",
            Some("google"),
            base_ms - offset,
        )
        .expect("record frequent google");
    }
    rb::record_query_history_at_for_test("gg rust singlehit", Some("google"), base_ms - 10_000)
        .expect("record newer single google");

    let mut state = State::default();

    apply_query(&mut state, "=10");
    assert_eq!(state.ghost_suffix, "0+23");
    let accepted = poll_search(state.history_action("accept-full".to_string()));
    state.apply_search_snapshot(accepted);
    assert_eq!(state.query, "=100+23");
    assert!(state.ghost_suffix.is_empty());
    assert_eq!(
        state.items.first().map(|item| item.title.as_str()),
        Some("123")
    );

    apply_query(&mut state, "gg ");
    assert_eq!(state.trigger_kind, "google");
    assert!(state.query_input.is_empty());
    assert!(state.ghost_suffix.is_empty());

    apply_query(&mut state, "gg r");
    assert_eq!(state.query_input, "r");
    assert_eq!(state.ghost_suffix, "ust async runtime");

    let w1 = poll_search(state.history_action("accept-word".to_string()));
    state.apply_search_snapshot(w1);
    assert_eq!(state.query, "gg rust");
    assert_eq!(state.query_input, "rust");
    assert_eq!(state.ghost_suffix, " async runtime");

    let w2 = poll_search(state.history_action("accept-word".to_string()));
    state.apply_search_snapshot(w2);
    assert_eq!(state.query, "gg rust async");
    assert_eq!(state.ghost_suffix, " runtime");

    state.vim_mode = true;
    drop(state.handle_escape());
    assert!(state.vim_normal);
    assert!(state.ghost_suffix.is_empty());
    state.enter_insert();
    assert!(!state.vim_normal);
    assert_eq!(state.ghost_suffix, " runtime");

    let w3 = poll_search(state.history_action("accept-word".to_string()));
    state.apply_search_snapshot(w3);
    assert_eq!(state.query, "gg rust async runtime");
    assert!(state.ghost_suffix.is_empty());

    // 48-char query_input cap shows ghost suffix, while 49 chars suppresses overflow.
    state.vim_mode = false;
    let cjk_50 = format!("gg {}", "字".repeat(50));
    rb::record_query_history_at_for_test(&cjk_50, Some("google"), base_ms - 1_000)
        .expect("record 50-char cjk");
    apply_query(&mut state, &format!("gg {}", "字".repeat(48)));
    assert_eq!(state.ghost_suffix, "字字");
    apply_query(&mut state, &format!("gg {}", "字".repeat(49)));
    assert!(state.ghost_suffix.is_empty());
}

#[test]
fn recording_excludes_secrets_and_respects_settings_disable_and_clear() {
    let _lock = rb::launcher_test_guard();
    let _runtime = rb::install();
    let _hist = rb::ClearQueryHistoryGuard::new();

    // Empty result list does not record unexecuted queries.
    let mut state = State {
        query: "unmatched-typo".to_string(),
        ..State::default()
    };
    drop(state.activate_selected(false));
    assert_eq!(rb::query_history_count(), 0);

    // Activating a valid result records the query synchronously without polling host pasteboard I/O.
    apply_query(&mut state, "=7*8");
    drop(state.activate_selected(false));
    assert_eq!(state.status_toast, "Working…");
    assert_eq!(rb::query_history_count(), 1);
    assert_eq!(rb::search_query_history("", 5)[0].entry.query, "=7*8");

    // Sensitive triggers and secret payloads are never recorded.
    assert!(rb::record_query_history("bw prod-database", Some("bitwarden")).is_none());
    assert!(rb::record_query_history("totp github", Some("totp-vault")).is_none());
    assert!(rb::record_query_history("gh abc", Some("totp-vault")).is_none());
    assert!(rb::record_query_history("sk-proj-1234567890abcdef", None).is_none());
    assert!(rb::record_query_history("ghp_1234567890abcdef", None).is_none());
    assert!(rb::record_query_history("Bearer supersecrettoken123456", None).is_none());
    assert_eq!(rb::query_history_count(), 1);

    // Falsifiable sensitive-trigger ghost suppression check ("none" shows ghost -> "totp-vault" clears it).
    let seeded_tv = rb::record_query_history("tv 789012", None).expect("non-sensitive bare tv");
    state.query = "tv 7".to_string();
    state.query_input = "7".to_string();
    state.trigger_kind = "none".to_string();
    state.refresh_ghost_suggestion();
    assert_eq!(state.ghost_suffix, "89012");
    state.trigger_kind = "totp-vault".to_string();
    state.refresh_ghost_suggestion();
    assert!(state.ghost_suffix.is_empty());
    assert!(rb::delete_query_history_entry(seeded_tv.id));

    // Disabling query history stops new recordings and hides ghost autosuggestions.
    rb::set_query_history_enabled(false).expect("disable history");
    apply_query(&mut state, "=7");
    assert!(state.ghost_suffix.is_empty());
    apply_query(&mut state, "=9*9");
    drop(state.activate_selected(false));
    assert_eq!(rb::query_history_count(), 1);

    // Re-enabling restores ghost autosuggestions; clear wipes all entries.
    rb::set_query_history_enabled(true).expect("enable history");
    apply_query(&mut state, "=7");
    assert_eq!(state.ghost_suffix, "*8");

    rb::clear_query_history();
    assert_eq!(rb::query_history_count(), 0);
    let reload = poll_search(state.reload_host_config());
    if !reload.stale {
        state.apply_search_snapshot(reload);
    }
    assert!(state.ghost_suffix.is_empty());
}

#[test]
fn relative_timestamps_and_utf8_segment_builders_handle_boundaries_and_locales() {
    assert_eq!(format_relative_history_time(50_000, 10_000, "en"), "just now");
    assert_eq!(format_relative_history_time(50_000, 10_000, "zh-CN"), "刚刚");
    assert_eq!(format_relative_history_time(0, 44_999, "en"), "just now");
    assert_eq!(format_relative_history_time(0, 45_000, "en"), "1m ago");
    assert_eq!(format_relative_history_time(0, 45_000, "zh-CN"), "1 分钟前");
    assert_eq!(format_relative_history_time(0, 3_599_999, "en"), "59m ago");
    assert_eq!(format_relative_history_time(0, 3_600_000, "en"), "1h ago");
    assert_eq!(format_relative_history_time(0, 3 * 3_600_000, "zh-CN"), "3 小时前");
    assert_eq!(format_relative_history_time(0, 86_399_999, "en"), "23h ago");
    assert_eq!(format_relative_history_time(0, 86_400_000, "en"), "1d ago");
    assert_eq!(format_relative_history_time(0, 29 * 86_400_000, "en"), "29d ago");
    assert_eq!(format_relative_history_time(0, 30 * 86_400_000, "en"), "1mo ago");
    assert_eq!(format_relative_history_time(0, 65 * 86_400_000, "zh-CN"), "2 个月前");

    let segs = build_history_segments(
        "🦀 rust",
        &[(1, 3), (6, 5), (5, 5), (5, 9), (7, 9), (5, 99)],
    );
    assert_eq!(segs.len(), 2);
    assert_eq!((segs[0].text.as_str(), segs[0].is_match), ("🦀 ", false));
    assert_eq!((segs[1].text.as_str(), segs[1].is_match), ("rust", true));

    let empty_segs = build_history_segments("", &[]);
    assert_eq!(empty_segs.len(), 1);
    assert_eq!((empty_segs[0].text.as_str(), empty_segs[0].is_match), ("", false));

    let sanitized = build_history_segments("a\r\nb\tc", &[(0, 1)]);
    assert_eq!((sanitized[0].text.as_str(), sanitized[0].is_match), ("a", true));
    assert_eq!((sanitized[1].text.as_str(), sanitized[1].is_match), (" b c", false));
}
