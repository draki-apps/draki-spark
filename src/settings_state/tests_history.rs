use super::super::*;
use crate::runtime_bridge as rb;

#[test]
fn settings_general_toggles_query_history_persists_preference_handles_save_errors_and_clears() {
    let _lock = rb::launcher_test_guard();
    let _runtime = rb::install();
    let _hist = rb::ClearQueryHistoryGuard::new();

    let prefs_path = rb::test_preferences_path();
    std::fs::write(
        &prefs_path,
        br#"{"theme":"dark","query_history_enabled":true}"#,
    )
    .expect("seed sibling prefs");

    rb::record_query_history("gg draki gpui", Some("google")).expect("record entry 1");
    rb::record_query_history("=64*64", None).expect("record entry 2");

    let mut state = State::default();
    state.reload_local();
    assert!(state.query_history_enabled);
    assert_eq!(state.query_history_count, 2);

    // Toggle off persists false without dropping sibling keys, keeps stored entries, and reloads into fresh State.
    state.toggle_query_history();
    assert!(!state.query_history_enabled);
    assert!(!rb::load_query_history_enabled());
    assert_eq!(state.query_history_count, 2);
    assert!(rb::record_query_history("gg blocked", Some("google")).is_none());

    let raw: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&prefs_path).expect("read prefs"))
            .expect("parse prefs");
    assert_eq!(raw["theme"], "dark");
    assert_eq!(raw["query_history_enabled"], false);

    let mut reloaded = State::default();
    reloaded.reload_local();
    assert!(!reloaded.query_history_enabled);
    assert_eq!(reloaded.query_history_count, 2);

    // Failed persistence (directory blocking preferences.json) keeps prior flag and surfaces error toast.
    std::fs::remove_file(&prefs_path).expect("remove prefs file");
    std::fs::create_dir(&prefs_path).expect("block prefs with directory");
    state.toggle_query_history();
    assert!(
        !state.query_history_enabled,
        "failed save must not flip query_history_enabled"
    );
    assert!(
        state
            .status_toast
            .starts_with("Could not save query history setting:"),
        "unexpected toast: {}",
        state.status_toast
    );
    std::fs::remove_dir(&prefs_path).expect("unblock prefs directory");

    // Toggle back on persists true and immediately resumes recording.
    state.toggle_query_history();
    assert!(state.query_history_enabled);
    assert!(rb::load_query_history_enabled());
    rb::record_query_history("f Cargo.toml", Some("files")).expect("record after re-enable");
    state.on_config_changed();
    assert_eq!(state.query_history_count, 3);

    // Clear History empties the store, is idempotent when already empty, and localizes feedback.
    state.effective_locale = "en".to_string();
    state.clear_query_history();
    assert_eq!(state.query_history_count, 0);
    assert_eq!(rb::query_history_count(), 0);
    assert_eq!(state.status_toast, "Cleared query history");

    state.clear_query_history();
    assert_eq!(state.query_history_count, 0);
    assert_eq!(state.status_toast, "Cleared query history");

    rb::record_query_history("=8*8", None).expect("record before zh clear");
    state.on_config_changed();
    assert_eq!(state.query_history_count, 1);

    state.effective_locale = "zh-CN".to_string();
    state.clear_query_history();
    assert_eq!(state.query_history_count, 0);
    assert_eq!(state.status_toast, "已清空查询历史");
}
