use super::super::*;
use super::*;

#[test]
fn snippet_editor_refills_appends_and_clears() {
    let mut state = State {
        snippets: vec![SnippetDisplay {
            id: "daily".to_string(),
            name: "Daily Standup".to_string(),
            keywords: vec!["standup".to_string(), "daily".to_string()],
            keywords_text: "standup, daily".to_string(),
            body: "Date: {date}\n- Today:".to_string(),
            body_preview: "Date: {date} - Today:".to_string(),
        }],
        snippet_count: 1,
        ..State::default()
    };
    state.edit_snippet("missing".to_string());
    assert!(state.status_toast.contains("not found"));
    state.edit_snippet("daily".to_string());
    assert_eq!(state.snippet_id, "daily");
    assert_eq!(state.snippet_name, "Daily Standup");
    assert_eq!(state.snippet_keywords, "standup, daily");
    assert_eq!(state.snippet_body, "Date: {date}\n- Today:");
    state.append_snippet_token("{clipboard}".to_string());
    assert!(state.snippet_body.ends_with(" {clipboard}"));
    state.clear_snippet_draft();
    assert!(state.snippet_id.is_empty());
    assert!(state.snippet_name.is_empty());
    assert!(state.snippet_keywords.is_empty());
    assert!(state.snippet_body.is_empty());
}

#[test]
fn snippet_save_refreshes_the_list_and_clears_the_draft() {
    let mut state = State {
        snippet_name: "  ".to_string(),
        snippet_body: "body".to_string(),
        ..State::default()
    };
    state.save_snippet();
    assert_eq!(state.status_toast, "Snippet name and body are required");

    state.snippet_id = "daily".to_string();
    state.snippet_name = "Daily Standup".to_string();
    state.snippet_keywords = "standup, daily, standup".to_string();
    state.snippet_body = "Date: {date}\n- Today:".to_string();
    state.finish_snippet_save(vec![crate::runtime_bridge::SnippetCard {
        id: "daily".to_string(),
        name: "Daily Standup".to_string(),
        keywords: parse_snippet_keywords("standup, daily, standup"),
        body: "Date: {date}\n- Today:".to_string(),
    }]);
    assert!(state.snippet_id.is_empty());
    assert!(state.snippet_body.is_empty());
    assert_eq!(state.snippets.len(), 1);
    assert_eq!(state.snippet_count, 1);
    assert_eq!(state.snippets[0].keywords_text, "standup, daily");
    assert_eq!(state.snippets[0].body_preview, "Date: {date} - Today:");
    assert_eq!(state.status_toast, "Snippet saved");

    state.edit_snippet("daily".to_string());
    state.finish_snippet_delete("daily", Vec::new());
    assert!(state.snippets.is_empty());
    assert_eq!(state.snippet_count, 0);
    assert!(state.snippet_id.is_empty());
    assert_eq!(state.status_toast, "Snippet deleted");
}

#[test]
fn browser_source_cards_keep_their_enabled_flag() {
    let mapped = map_browser_sources(vec![
        crate::runtime_bridge::BrowserSourceCard {
            id: "chrome".to_string(),
            name: "Chrome".to_string(),
            enabled: true,
        },
        crate::runtime_bridge::BrowserSourceCard {
            id: "edge".to_string(),
            name: "Edge".to_string(),
            enabled: false,
        },
    ]);
    assert!(mapped[0].enabled);
    assert!(!mapped[1].enabled);
    let state = State {
        browser_sources: mapped,
        ..State::default()
    };
    let next = state
        .browser_sources
        .iter()
        .find(|source| source.id == "edge")
        .map(|source| !source.enabled);
    assert_eq!(next, Some(true));
}

#[test]
fn quicklink_draft_appends_query_tokens_and_rejects_blanks() {
    let mut state = State::default();
    state.save_quicklink();
    assert_eq!(
        state.status_toast,
        "Quicklink name, keyword, and URL are required"
    );
    state.quicklink_name = "Crates".to_string();
    state.quicklink_keyword = "crate".to_string();
    state.quicklink_url = "https://crates.io/search?q=".to_string();
    state.append_quicklink_token("{query}".to_string());
    assert!(state.quicklink_url.ends_with("{query}"));
    state.append_quicklink_token("{raw_query}".to_string());
    assert!(state.quicklink_url.contains("{raw_query}"));
}

#[test]
fn updater_event_fills_the_download_card() {
    let mut state = State::default();
    state.on_updater_state(
        r#"{"status":"downloading","current_version":"0.1.0","available_version":"0.2.0","release_notes":"Faster search","progress_percent":40,"downloaded_bytes":4,"total_bytes":10,"message":"Downloading update","used_differential":false}"#
            .to_string(),
    );
    assert_eq!(state.updater_status, "downloading");
    assert_eq!(state.updater_available_version, "0.2.0");
    assert_eq!(state.updater_progress, 40);
    assert_eq!(state.updater_notes, "Faster search");
}

#[test]
fn locale_event_switches_between_english_and_chinese() {
    let _guard = crate::runtime_bridge::launcher_test_guard();
    let mut state = State::default();
    state.on_locale_changed("zh-CN".to_string());
    assert_eq!(state.effective_locale, "zh-CN");
    state.on_locale_changed("en".to_string());
    assert_eq!(state.effective_locale, "en");
}
