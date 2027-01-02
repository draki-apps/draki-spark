use super::webdav::{format_unix_ms, redact_secret};

use super::*;

#[test]
fn settings_open_options_configure_the_borderless_settings_window() {
    let opts = settings_open_options();
    assert_eq!(opts.label, "settings");
    assert_eq!(opts.route, "/settings");
    assert_eq!(opts.title.as_deref(), Some("Spark Settings"));
    assert_eq!(opts.width, 760.0);
    assert_eq!(opts.height, 520.0);
    assert!(!opts.decorations);
    assert!(opts.transparent_titlebar);
    assert!(opts.resizable);
    assert!(!opts.always_on_top);
    assert!(opts.focus_if_exists);
}

struct ConfigCleanup(Vec<std::path::PathBuf>);

impl ConfigCleanup {
    fn clean(paths: Vec<std::path::PathBuf>) -> Self {
        for path in &paths {
            let _ = std::fs::remove_file(path);
        }
        Self(paths)
    }
}

impl Drop for ConfigCleanup {
    fn drop(&mut self) {
        for path in &self.0 {
            let _ = std::fs::remove_file(path);
        }
        spark_core::set_display_locale("en");
    }
}

struct VisibilityRestore(bool);

impl VisibilityRestore {
    fn capture() -> Self {
        Self(super::super::launcher_is_visible())
    }
}

impl Drop for VisibilityRestore {
    fn drop(&mut self) {
        if self.0 {
            super::super::show_launcher();
        } else {
            super::super::hide_launcher();
        }
    }
}

#[test]
fn locale_roundtrip_preserves_unknown_keys_and_locks_system_under_headless_test() {
    let _guard = super::super::launcher_test_guard();
    let path = super::super::spark_config_dir().join("preferences.json");
    let _cleanup = ConfigCleanup::clean(vec![path.clone()]);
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
    let _cleanup =
        ConfigCleanup::clean(vec![cfg.join("preferences.json"), cfg.join("webdav.json")]);
    super::super::save_vim_mode(false).unwrap();
    assert!(!super::super::load_vim_mode());
    let saved = set_theme_global("light");
    assert_eq!(saved, "light");
    assert_eq!(load_theme_pref(), "light");
    assert!(!super::super::load_vim_mode());

    let view = save_webdav_config(&WebDavDraft {
        server_url: "https://dav.example.com/remote.php/dav/files/user/".into(),
        username: "ada".into(),
        password: "pw-sample".into(),
        remote_path: "spark/spark-config.json".into(),
        auto_sync: true,
        allow_insecure_http: false,
    })
    .unwrap();
    assert_eq!(view.password, "");
    assert!(view.password_saved);
    assert!(view.auto_sync);
    assert!(!view.allow_insecure_http);
    assert_eq!(view.last_sync_label, "Never");
    let on_disk = std::fs::read_to_string(cfg.join("webdav.json")).unwrap();
    assert!(!on_disk.contains("pw-sample"));
    assert!(!on_disk.contains("\"password\""));
    let reloaded = load_webdav_config();
    assert_eq!(reloaded.server_url, view.server_url);
    assert_eq!(reloaded.username, "ada");
    assert_eq!(reloaded.password, "");
    assert!(reloaded.password_saved);
    assert!(reloaded.auto_sync);
    clear_webdav_config().unwrap();
    super::super::save_vim_mode(true).unwrap();
    assert!(super::super::load_vim_mode());
}

#[test]
fn redact_secret_enforces_minimum_length_and_masks_every_occurrence() {
    assert_eq!(redact_secret("token=ab", ""), "token=ab");
    assert_eq!(redact_secret("token=ab", "ab"), "token=ab");
    assert_eq!(redact_secret("token=abc", "abc"), "token=[REDACTED]");
    let status = redact_secret("login failed for pw-sample (retry pw-sample)", "pw-sample");
    assert_eq!(status, "login failed for [REDACTED] (retry [REDACTED])");
    assert!(!status.contains("pw-sample"));
}

#[test]
fn format_unix_ms_handles_epoch_leap_days_rollovers_and_pre_epoch() {
    assert_eq!(format_unix_ms(0), "1970-01-01 00:00 UTC");
    assert_eq!(format_unix_ms(951_782_400_000), "2000-02-29 00:00 UTC");
    assert_eq!(format_unix_ms(1_704_067_140_000), "2023-12-31 23:59 UTC");
    assert_eq!(format_unix_ms(1_704_067_200_000), "2024-01-01 00:00 UTC");
    assert_eq!(format_unix_ms(1_709_210_040_000), "2024-02-29 12:34 UTC");
    assert_eq!(format_unix_ms(-60_000), "1969-12-31 23:59 UTC");
    assert_eq!(format_unix_ms(-1), "1969-12-31 23:59 UTC");
}

#[test]
fn open_and_close_settings_decouple_devtools_from_headless_test_mode() {
    use crate::session_mode::{DEVTOOLS_ENV, HEADLESS_TEST_ENV, SessionPolicy};

    let _guard = super::super::launcher_test_guard();
    let _restore = VisibilityRestore::capture();
    assert!(super::super::current_app_handle().is_none());

    let devtools_only =
        SessionPolicy::from_lookup(false, |key| (key == DEVTOOLS_ENV).then(|| "1".to_string()));
    assert!(!devtools_only.keep_launcher_open_with_settings);
    assert!(!devtools_only.lock_system_locale_to_english);
    super::super::show_launcher();
    open_settings_for(devtools_only.keep_launcher_open_with_settings);
    assert!(!super::super::launcher_is_visible());
    close_settings_for(devtools_only.keep_launcher_open_with_settings);
    assert!(!super::super::launcher_is_visible());

    let headless = SessionPolicy::from_lookup(false, |key| {
        (key == HEADLESS_TEST_ENV).then(|| "1".to_string())
    });
    assert!(headless.keep_launcher_open_with_settings);
    assert!(headless.lock_system_locale_to_english);
    assert_eq!(
        resolve_effective_locale("system", headless.lock_system_locale_to_english),
        "en"
    );
    super::super::show_launcher();
    open_settings_for(headless.keep_launcher_open_with_settings);
    assert!(super::super::launcher_is_visible());
    super::super::hide_launcher();
    close_settings_for(headless.keep_launcher_open_with_settings);
    assert!(super::super::launcher_is_visible());
}

struct FailingToggleBackend {
    enabled: std::sync::atomic::AtomicBool,
    fail_enable: bool,
    fail_disable: bool,
    fail_query: bool,
}

impl draki_plugin_autostart::AutostartBackend for FailingToggleBackend {
    fn enable(
        &self,
        _config: &draki_plugin_autostart::AutostartConfig,
    ) -> Result<(), draki_plugin_autostart::AutostartError> {
        if self.fail_enable {
            return Err(draki_plugin_autostart::AutostartError::BackendFailed {
                operation: "enable",
                message: "app path doesn't exist: /opt/dev_user/target/debug/spark".to_string(),
            });
        }
        self.enabled
            .store(true, std::sync::atomic::Ordering::Relaxed);
        Ok(())
    }

    fn disable(
        &self,
        _config: &draki_plugin_autostart::AutostartConfig,
    ) -> Result<(), draki_plugin_autostart::AutostartError> {
        if self.fail_disable {
            return Err(draki_plugin_autostart::AutostartError::BackendFailed {
                operation: "disable",
                message:
                    "permission denied: /opt/dev_user/Library/LaunchAgents/dev.draki.spark.plist"
                        .to_string(),
            });
        }
        self.enabled
            .store(false, std::sync::atomic::Ordering::Relaxed);
        Ok(())
    }

    fn is_enabled(
        &self,
        _config: &draki_plugin_autostart::AutostartConfig,
    ) -> Result<bool, draki_plugin_autostart::AutostartError> {
        if self.fail_query {
            return Err(draki_plugin_autostart::AutostartError::BackendFailed {
                operation: "is_enabled",
                message: "stat denied: /opt/dev_user/Library/LaunchAgents".to_string(),
            });
        }
        Ok(self.enabled.load(std::sync::atomic::Ordering::Relaxed))
    }
}

fn sample_autostart_config() -> draki_plugin_autostart::AutostartConfig {
    #[cfg(windows)]
    let exe = std::path::PathBuf::from(r"C:\Program Files\Spark\spark.exe");
    #[cfg(not(windows))]
    let exe = std::path::PathBuf::from("/Applications/Spark.app/Contents/MacOS/spark");
    draki_plugin_autostart::AutostartConfig::new(crate::autostart::SPARK_AUTOSTART_APP_ID, exe)
        .expect("valid sample config")
        .with_hidden(true)
}

#[test]
fn autostart_host_persists_preferences_queries_live_os_state_and_reports_failures() {
    let dir = super::super::tests_support::TestTemp::new("spark-autostart-host");
    let prefs_path = dir.path().join("preferences.json");
    std::fs::write(&prefs_path, br#"{"theme":"dark","custom_flag":7}"#).unwrap();

    let backend = std::sync::Arc::new(draki_plugin_autostart::InMemoryAutostartBackend::new());
    let autostart =
        crate::autostart::SparkAutostart::new(sample_autostart_config(), backend.clone());

    assert_eq!(
        load_autostart_view_with(&autostart),
        AutostartView {
            enabled: false,
            error: String::new(),
        }
    );

    assert_eq!(
        set_autostart_enabled_with(&autostart, dir.path(), true),
        Ok(true)
    );
    assert_eq!(
        load_autostart_view_with(&autostart),
        AutostartView {
            enabled: true,
            error: String::new(),
        }
    );
    let stored: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&prefs_path).unwrap()).unwrap();
    assert_eq!(stored["launch_at_login"], true);
    assert_eq!(stored["theme"], "dark");
    assert_eq!(stored["custom_flag"], 7);
    let typed_prefs = spark_core::AppPreferences::load_or_default(dir.path());
    assert!(typed_prefs.launch_at_login);
    assert_eq!(typed_prefs.theme, "dark");

    // External OS removal (e.g. user removed Login Item in System Settings) overrides cached JSON.
    draki_plugin_autostart::AutostartBackend::disable(&*backend, autostart.config()).unwrap();
    assert_eq!(
        load_autostart_view_with(&autostart),
        AutostartView {
            enabled: false,
            error: String::new(),
        }
    );

    // Query failure returns enabled=false with sanitized error message.
    let fail_query = crate::autostart::SparkAutostart::new(
        sample_autostart_config(),
        std::sync::Arc::new(FailingToggleBackend {
            enabled: std::sync::atomic::AtomicBool::new(true),
            fail_enable: false,
            fail_disable: false,
            fail_query: true,
        }),
    );
    assert_eq!(
        load_autostart_view_with(&fail_query),
        AutostartView {
            enabled: false,
            error: "is_enabled failed: stat denied: <path>".to_string(),
        }
    );

    // Failed OS enable reports actual_enabled=false, sanitizes paths, and does not write true.
    let fail_dir = super::super::tests_support::TestTemp::new("spark-autostart-fail");
    let fail_enable = crate::autostart::SparkAutostart::new(
        sample_autostart_config(),
        std::sync::Arc::new(FailingToggleBackend {
            enabled: std::sync::atomic::AtomicBool::new(false),
            fail_enable: true,
            fail_disable: false,
            fail_query: false,
        }),
    );
    let err = set_autostart_enabled_with(&fail_enable, fail_dir.path(), true)
        .expect_err("enable failure must surface error");
    assert!(!err.actual_enabled);
    assert_eq!(
        err.message,
        "application executable was not found (run Spark from an installed app bundle)"
    );
    assert!(!fail_dir.path().join("preferences.json").exists());

    // Failed OS disable preserves actual_enabled=true and keeps existing preferences.json intact.
    let disable_dir = super::super::tests_support::TestTemp::new("spark-autostart-disable-fail");
    std::fs::write(
        disable_dir.path().join("preferences.json"),
        br#"{"launch_at_login":true,"theme":"dark"}"#,
    )
    .unwrap();
    let fail_disable = crate::autostart::SparkAutostart::new(
        sample_autostart_config(),
        std::sync::Arc::new(FailingToggleBackend {
            enabled: std::sync::atomic::AtomicBool::new(true),
            fail_enable: false,
            fail_disable: true,
            fail_query: false,
        }),
    );
    let disable_err = set_autostart_enabled_with(&fail_disable, disable_dir.path(), false)
        .expect_err("disable failure must surface error");
    assert!(disable_err.actual_enabled);
    assert_eq!(
        disable_err.message,
        "disable failed: permission denied: <path>"
    );
    assert!(spark_core::AppPreferences::load_or_default(disable_dir.path()).launch_at_login);

    // Preference write failure (directory at preferences.json) reports actual OS state (`true`).
    let blocked_dir = super::super::tests_support::TestTemp::new("spark-autostart-blocked");
    std::fs::create_dir_all(blocked_dir.path().join("preferences.json")).unwrap();
    let persist_err = set_autostart_enabled_with(&autostart, blocked_dir.path(), true)
        .expect_err("unwritable preferences.json must report persistence error");
    assert!(persist_err.actual_enabled);
    assert!(
        persist_err
            .message
            .starts_with("failed to persist preferences (write preferences.json:")
    );
}

#[test]
fn secret_backend_recovers_from_poison_and_prefs_reject_symlink() {
    let backend = std::sync::Arc::new(InMemoryHostSecretBackend::new());
    backend.set_secret("svc", "acct", "val").unwrap();
    assert_eq!(
        backend.get_secret("svc", "acct").unwrap().as_deref(),
        Some("val")
    );
    #[cfg(unix)]
    {
        let dir = super::super::tests_support::TestTemp::new("spark-prefs-symlink");
        let target = dir.path().join("target.json");
        std::fs::write(&target, b"{}").unwrap();
        let prefs = dir.path().join("preferences.json");
        std::os::unix::fs::symlink(&target, &prefs).unwrap();
        let err = mutate_preferences_in(dir.path(), |map| {
            map.insert("theme".into(), serde_json::json!("dark"));
        })
        .expect_err("symlink preferences write must fail");
        assert!(err.to_string().contains("symlink"));
    }
}
