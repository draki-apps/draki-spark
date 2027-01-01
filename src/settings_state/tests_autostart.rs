use super::super::*;

#[test]
fn autostart_settings_toggles_reconciles_bilingual_errors_and_handles_plugin_events() {
    let _guard = crate::runtime_bridge::launcher_test_guard();
    let _autostart = crate::runtime_bridge::ClearAutostartGuard::new();

    let mut state = State::default();
    state.load_settings();
    assert!(!state.launch_at_login);
    assert!(state.autostart_error.is_empty());

    state.toggle_launch_at_login();
    assert!(state.launch_at_login);
    assert!(state.autostart_error.is_empty());

    let mut reloaded = State::default();
    reloaded.load_settings();
    assert!(reloaded.launch_at_login);

    // Initial load view carrying a query error displays localized inline error banner.
    state.effective_locale = "en".to_string();
    state.apply_autostart_view(crate::runtime_bridge::AutostartView {
        enabled: false,
        error: "is_enabled failed: stat denied".to_string(),
    });
    assert!(!state.launch_at_login);
    assert_eq!(
        state.autostart_error,
        "Could not update Launch at Login: is_enabled failed: stat denied"
    );

    // Failed disable keeps switch ON and formats exact English error feedback + toast.
    state.apply_autostart_toggle(Err(crate::runtime_bridge::AutostartToggleError {
        actual_enabled: true,
        message: "disable failed: permission denied".to_string(),
    }));
    assert!(state.launch_at_login);
    assert_eq!(
        state.autostart_error,
        "Could not update Launch at Login: disable failed: permission denied"
    );
    assert_eq!(state.status_toast, state.autostart_error);

    // Failed enable under zh-CN reverts switch OFF and formats exact Chinese error feedback + toast.
    state.effective_locale = "zh-CN".to_string();
    state.apply_autostart_toggle(Err(crate::runtime_bridge::AutostartToggleError {
        actual_enabled: false,
        message: "application executable was not found (run Spark from an installed app bundle)"
            .to_string(),
    }));
    assert!(!state.launch_at_login);
    assert_eq!(
        state.autostart_error,
        "无法更新开机自启: application executable was not found (run Spark from an installed app bundle)"
    );
    assert_eq!(state.status_toast, state.autostart_error);

    // Subsequent successful toggle clears previous error banner.
    state.launch_at_login = true;
    state.toggle_launch_at_login();
    assert!(!state.launch_at_login);
    assert!(state.autostart_error.is_empty());

    // `on_autostart_error` reconciles stale UI `true` back to live backend `false`,
    // redacts non-shortcut absolute paths, and updates `status_toast`.
    state.effective_locale = "en".to_string();
    state.launch_at_login = true;
    state.on_autostart_error(
        "write denied for `/Users/private_person/Library/LaunchAgents/dev.draki.spark.plist`"
            .to_string(),
    );
    assert!(!state.launch_at_login);
    assert_eq!(
        state.autostart_error,
        "Could not update Launch at Login: write denied for `<path>`"
    );
    assert_eq!(state.status_toast, state.autostart_error);

    // Unrelated app_name and malformed JSON are ignored safely.
    state.on_autostart_status(r#"{"app_name":"other.app","enabled":true}"#.to_string());
    assert!(!state.launch_at_login);
    assert!(!state.autostart_error.is_empty());

    state.on_autostart_status("not-json".to_string());
    assert!(!state.launch_at_login);

    // Matching app_name updates state and clears error; wildcard empty app_name also transitions true -> false.
    state.on_autostart_status(r#"{"app_name":"dev.draki.spark","enabled":true}"#.to_string());
    assert!(state.launch_at_login);
    assert!(state.autostart_error.is_empty());

    state.on_autostart_status(r#"{"app_name":"","enabled":false}"#.to_string());
    assert!(!state.launch_at_login);
}
