use super::webdav::{format_unix_ms, redact_secret};

use super::*;

#[test]
fn settings_payload_uses_camel_case_window_options() {
    let payload = settings_open_payload();
    let value: serde_json::Value = serde_json::from_str(&payload).unwrap();
    assert_eq!(value["label"], "settings");
    assert_eq!(value["route"], "/settings");
    assert_eq!(value["title"], "Spark Settings");
    assert_eq!(value["width"], 760.0);
    assert_eq!(value["height"], 520.0);
    assert_eq!(value["decorations"], false);
    assert_eq!(value["transparentTitlebar"], true);
    assert_eq!(value["resizable"], true);
    assert_eq!(value["alwaysOnTop"], false);
    assert_eq!(value["focusIfExists"], true);
}

struct ConfigCleanup(Vec<std::path::PathBuf>);

impl Drop for ConfigCleanup {
    fn drop(&mut self) {
        for path in &self.0 {
            let _ = std::fs::remove_file(path);
        }
        spark_core::set_display_locale("en");
    }
}

#[test]
fn locale_roundtrip_preserves_unknown_keys_and_locks_system_under_devtools() {
    let _guard = super::super::launcher_test_guard();
    let path = super::super::spark_config_dir().join("preferences.json");
    let _cleanup = ConfigCleanup(vec![path.clone()]);
    let _ = std::fs::remove_file(&path);
    assert_eq!(load_locale_pref(), "system");
    std::fs::create_dir_all(super::super::spark_config_dir()).unwrap();
    std::fs::write(&path, br#"{"theme":"dark","extra":1}"#).unwrap();
    let (saved, effective) = save_locale_pref("zh_CN").unwrap();
    assert_eq!(saved, "zh-CN");
    assert_eq!(effective, "zh-CN");
    assert_eq!(load_locale_pref(), "zh-CN");
    assert_eq!(effective_locale(), "zh-CN");
    let stored: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(stored["theme"], "dark");
    assert_eq!(stored["extra"], 1);
    assert_eq!(stored["locale"], "zh-CN");

    let (saved, effective) = save_locale_pref("system").unwrap();
    assert_eq!(saved, "system");
    assert_eq!(load_locale_pref(), "system");
    assert!(matches!(effective.as_str(), "en" | "zh-CN"));
    assert_eq!(resolve_effective_locale("system", true), "en");
    assert_eq!(resolve_effective_locale("zh-CN", true), "zh-CN");
}

#[test]
fn theme_save_preserves_vim_mode_and_webdav_password_stays_out_of_status() {
    let _guard = super::super::launcher_test_guard();
    let cfg = super::super::spark_config_dir();
    let _cleanup = ConfigCleanup(vec![cfg.join("preferences.json"), cfg.join("webdav.json")]);
    let saved = set_theme_global("light");
    assert_eq!(saved, "light");
    assert_eq!(load_theme_pref(), "light");
    super::super::save_vim_mode(false).unwrap();
    assert_eq!(load_theme_pref(), "light");
    assert!(!super::super::load_vim_mode());

    let view = save_webdav_config(&WebDavDraft {
        server_url: "https://dav.example.com/remote.php/dav/files/user/".into(),
        username: "ada".into(),
        password: "pw-sample".into(),
        remote_path: "spark/spark-config.json".into(),
        auto_sync: true,
    })
    .unwrap();
    assert_eq!(view.password, "pw-sample");
    assert!(view.auto_sync);
    assert_eq!(view.last_sync_label, "Never");
    let reloaded = load_webdav_config();
    assert_eq!(reloaded.server_url, view.server_url);
    assert_eq!(reloaded.username, "ada");
    assert_eq!(reloaded.password, "pw-sample");
    assert!(reloaded.auto_sync);
    let status = redact_secret("login failed for pw-sample", "pw-sample");
    assert_eq!(status, "login failed for [REDACTED]");
    assert!(!status.contains("pw-sample"));
    super::super::save_vim_mode(true).unwrap();
    assert!(super::super::load_vim_mode());
}

#[test]
fn unix_epoch_formats_as_utc() {
    assert_eq!(format_unix_ms(0), "1970-01-01 00:00 UTC");
}

#[test]
fn open_and_close_settings_do_not_panic_without_a_window() {
    let _guard = super::super::launcher_test_guard();
    assert!(super::super::current_app_handle().is_none());
    super::super::show_launcher();
    assert!(super::super::launcher_is_visible());
    open_settings_for(true);
    assert!(super::super::launcher_is_visible());
    super::super::hide_launcher();
    assert!(!super::super::launcher_is_visible());
    close_settings_for(true);
    assert!(super::super::launcher_is_visible());
    open_settings_for(false);
    assert!(!super::super::launcher_is_visible());
}
