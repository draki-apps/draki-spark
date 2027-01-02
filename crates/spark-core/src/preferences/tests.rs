#[cfg(unix)]
use std::{fs::File, io::Read};

use super::*;

fn has_any_tmp_files(dir: &Path) -> bool {
    fs::read_dir(dir)
        .ok()
        .into_iter()
        .flatten()
        .flatten()
        .any(|entry| entry.file_name().to_string_lossy().ends_with(".tmp"))
}

#[test]
fn missing_preferences_use_defaults_and_do_not_create_a_file() {
    let dir = tempfile::tempdir().expect("tempdir");
    let loaded = AppPreferences::load_or_default(dir.path());
    assert_eq!(loaded, AppPreferences::default());
    assert_eq!(loaded.theme, "system");
    assert_eq!(loaded.locale, "system");
    assert_eq!(loaded.max_results, DEFAULT_MAX_RESULTS);
    assert!(loaded.vim_mode);
    assert!(loaded.auto_check_updates);
    assert!(!loaded.launch_at_login);
    assert!(loaded.query_history_enabled);
    assert!(!dir.path().join(FILE_NAME).exists());
    assert!(!dir.path().join(CORRUPT_BACKUP_FILE_NAME).exists());
    assert_eq!(loaded.effective_locale(), detect_system_locale());
    assert!(matches!(detect_system_locale(), "en" | "zh-CN"));
}

#[test]
fn save_creates_config_dir_and_round_trips() {
    let dir = tempfile::tempdir().expect("tempdir");
    let config_dir = dir.path().join("config");
    let prefs = AppPreferences {
        theme: "dark".to_owned(),
        locale: "zh-CN".to_owned(),
        max_results: 80,
        vim_mode: false,
        auto_check_updates: false,
        launch_at_login: true,
        query_history_enabled: false,
    };
    prefs.save(&config_dir).expect("save");
    let path = config_dir.join(FILE_NAME);
    assert!(path.is_file());
    assert!(!has_any_tmp_files(&config_dir));
    let text = fs::read_to_string(&path).expect("read");
    assert!(text.ends_with('\n'));
    let raw_json: serde_json::Value = serde_json::from_str(&text).expect("valid json");
    assert_eq!(raw_json["theme"], "dark");
    assert_eq!(raw_json["locale"], "zh-CN");
    assert_eq!(raw_json["max_results"], 80);
    assert_eq!(raw_json["vim_mode"], false);
    assert_eq!(raw_json["auto_check_updates"], false);
    assert_eq!(raw_json["launch_at_login"], true);
    assert_eq!(raw_json["query_history_enabled"], false);
    assert_eq!(AppPreferences::load_or_default(&config_dir), prefs);
}

#[test]
fn save_cleans_up_temp_file_when_atomic_rename_fails() {
    let dir = tempfile::tempdir().expect("tempdir");
    let blocking_dir = dir.path().join(FILE_NAME);
    fs::create_dir(&blocking_dir).expect("create blocking directory");
    let err = AppPreferences::default()
        .save(dir.path())
        .expect_err("saving over a directory must fail");
    assert!(err.to_string().contains("replace"));
    assert!(!has_any_tmp_files(dir.path()));
    assert!(blocking_dir.is_dir());
}

#[test]
fn partial_json_uses_defaults_without_rewriting() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join(FILE_NAME);
    let raw = r#"{"theme":"light","vim_mode":false}"#;
    fs::write(&path, raw).expect("write");
    let loaded = AppPreferences::load_or_default(dir.path());
    assert_eq!(loaded.theme, "light");
    assert_eq!(loaded.locale, "system");
    assert_eq!(loaded.max_results, DEFAULT_MAX_RESULTS);
    assert!(!loaded.vim_mode);
    assert!(loaded.auto_check_updates);
    assert!(!loaded.launch_at_login);
    assert!(loaded.query_history_enabled);
    assert_eq!(fs::read_to_string(&path).expect("read"), raw);

    let autostart_only = tempfile::tempdir().expect("tempdir");
    fs::write(
        autostart_only.path().join(FILE_NAME),
        r#"{"launch_at_login":true}"#,
    )
    .expect("write");
    let autostart_loaded = AppPreferences::load_or_default(autostart_only.path());
    assert!(autostart_loaded.launch_at_login);
    assert_eq!(autostart_loaded.theme, "system");
    assert!(autostart_loaded.vim_mode);
    assert!(autostart_loaded.query_history_enabled);

    let history_off_only = tempfile::tempdir().expect("tempdir");
    let history_off_path = history_off_only.path().join(FILE_NAME);
    let history_off_raw = r#"{"query_history_enabled":false}"#;
    fs::write(&history_off_path, history_off_raw).expect("write");
    let history_off_loaded = AppPreferences::load_or_default(history_off_only.path());
    assert!(!history_off_loaded.query_history_enabled);
    assert_eq!(history_off_loaded.theme, "system");
    assert_eq!(history_off_loaded.max_results, DEFAULT_MAX_RESULTS);
    assert!(history_off_loaded.vim_mode);
    assert_eq!(
        fs::read_to_string(&history_off_path).expect("read"),
        history_off_raw
    );

    let wrong_type = tempfile::tempdir().expect("tempdir");
    fs::write(
        wrong_type.path().join(FILE_NAME),
        r#"{"query_history_enabled":"false"}"#,
    )
    .expect("write wrong type");
    let fallback = AppPreferences::load_or_default(wrong_type.path());
    assert!(fallback.query_history_enabled);
    assert_eq!(
        fs::read(wrong_type.path().join(CORRUPT_BACKUP_FILE_NAME)).expect("corrupt backup"),
        br#"{"query_history_enabled":"false"}"#
    );
}

#[test]
fn corrupt_preferences_snapshot_backup_and_fall_back_without_overwriting_original() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join(FILE_NAME);
    let backup = dir.path().join(CORRUPT_BACKUP_FILE_NAME);
    fs::write(&path, "{\"broken\":").expect("write");
    assert_eq!(
        AppPreferences::load_or_default(dir.path()),
        AppPreferences::default()
    );
    assert_eq!(fs::read(&path).expect("read original"), b"{\"broken\":");
    assert_eq!(fs::read(&backup).expect("read backup"), b"{\"broken\":");
    assert!(!has_any_tmp_files(dir.path()));

    // Saving directly over an unread corrupt file also preserves the corrupt backup first.
    let direct_dir = tempfile::tempdir().expect("tempdir");
    let direct_path = direct_dir.path().join(FILE_NAME);
    let direct_backup = direct_dir.path().join(CORRUPT_BACKUP_FILE_NAME);
    fs::write(&direct_path, "not-json-at-all").expect("write corrupt");
    AppPreferences::default()
        .save(direct_dir.path())
        .expect("save over corrupt");
    assert_eq!(
        fs::read(&direct_backup).expect("direct backup"),
        b"not-json-at-all"
    );
    assert_eq!(
        AppPreferences::load_or_default(direct_dir.path()),
        AppPreferences::default()
    );
}

#[test]
fn oversized_preferences_cap_read_size_backup_prefix_and_return_defaults() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join(FILE_NAME);
    let backup = dir.path().join(CORRUPT_BACKUP_FILE_NAME);
    let huge = vec![b' '; MAX_PREFERENCES_BYTES + 4096];
    fs::write(&path, &huge).expect("write oversized");

    let loaded = AppPreferences::load_or_default(dir.path());
    assert_eq!(loaded, AppPreferences::default());
    let backed_up = fs::read(&backup).expect("bounded backup");
    assert_eq!(backed_up.len(), MAX_PREFERENCES_BYTES);
}

#[cfg(unix)]
#[test]
fn atomic_save_replaces_inode_instead_of_truncating_in_place() {
    use std::os::unix::fs::MetadataExt;

    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join(FILE_NAME);
    AppPreferences::default()
        .save(dir.path())
        .expect("first save");
    // Hold a file handle to the original inode while saving an updated configuration.
    let mut old_reader = File::open(&path).expect("open old");
    let old_ino = old_reader.metadata().expect("old meta").ino();

    let updated = AppPreferences {
        theme: "dark".to_owned(),
        max_results: 120,
        ..AppPreferences::default()
    };
    updated.save(dir.path()).expect("second save");

    let new_ino = fs::metadata(&path).expect("new meta").ino();
    assert_ne!(
        old_ino, new_ino,
        "atomic rename must install a new inode rather than truncating in place"
    );
    let mut old_contents = String::new();
    old_reader
        .read_to_string(&mut old_contents)
        .expect("read old handle");
    assert!(
        old_contents.contains("\"theme\": \"system\""),
        "existing readers must never observe a truncated partial file"
    );
    assert!(!has_any_tmp_files(dir.path()));
}

#[test]
fn persisted_enum_and_numeric_bounds_validate_on_load_and_save() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join(FILE_NAME);

    fs::write(
        &path,
        r#"{"theme":"  NEON ","locale":"zh_Hans","max_results":0}"#,
    )
    .expect("write low");
    let low = AppPreferences::load_or_default(dir.path());
    assert_eq!(low.theme, "system");
    assert_eq!(low.locale, "zh-CN");
    assert_eq!(low.max_results, MIN_MAX_RESULTS);

    fs::write(
        &path,
        r#"{"theme":"  DARK ","locale":"en_US.UTF-8","max_results":999999}"#,
    )
    .expect("write high");
    let high = AppPreferences::load_or_default(dir.path());
    assert_eq!(high.theme, "dark");
    assert_eq!(high.locale, "en");
    assert_eq!(high.max_results, MAX_MAX_RESULTS);

    fs::write(
        &path,
        r#"{"theme":"LIGHT","max_results":-42,"vim_mode":false}"#,
    )
    .expect("write negative");
    let negative = AppPreferences::load_or_default(dir.path());
    assert_eq!(negative.theme, "light");
    assert_eq!(negative.max_results, MIN_MAX_RESULTS);
    assert!(!negative.vim_mode);

    // Out-of-bounds fields passed to `save` are normalized on disk too.
    let unsanitized = AppPreferences {
        theme: "invalid-theme".to_owned(),
        locale: "zh_CN".to_owned(),
        max_results: 9_999,
        vim_mode: true,
        auto_check_updates: true,
        launch_at_login: false,
        query_history_enabled: true,
    };
    unsanitized.save(dir.path()).expect("save sanitized");
    let raw_saved: serde_json::Value =
        serde_json::from_slice(&fs::read(&path).expect("read saved")).expect("parse saved");
    assert_eq!(raw_saved["theme"], "system");
    assert_eq!(raw_saved["locale"], "zh-CN");
    assert_eq!(raw_saved["max_results"], MAX_MAX_RESULTS);
}

#[test]
fn locale_normalization_covers_aliases() {
    assert_eq!(normalize_locale("system"), "system");
    assert_eq!(normalize_locale("  "), "system");
    assert_eq!(normalize_locale("zh"), "zh-CN");
    assert_eq!(normalize_locale("zh_CN"), "zh-CN");
    assert_eq!(normalize_locale("zh-Hans"), "zh-CN");
    assert_eq!(normalize_locale("ZH-CN.UTF-8"), "zh-CN");
    assert_eq!(normalize_locale("en"), "en");
    assert_eq!(normalize_locale("en-US"), "en");
    assert_eq!(normalize_locale("en_GB.UTF-8"), "en");

    assert_eq!(normalize_theme("light"), "light");
    assert_eq!(normalize_theme("  DARK "), "dark");
    assert_eq!(normalize_theme("system"), "system");
    assert_eq!(normalize_theme("purple"), "system");

    let chinese = AppPreferences {
        locale: "zh_CN".to_owned(),
        ..AppPreferences::default()
    };
    assert_eq!(chinese.effective_locale(), "zh-CN");
    let english = AppPreferences {
        locale: "en-US".to_owned(),
        ..AppPreferences::default()
    };
    assert_eq!(english.effective_locale(), "en");
    assert_eq!(
        AppPreferences::default().effective_locale(),
        detect_system_locale()
    );

    assert_eq!(classify_runtime_locale(""), None);
    assert_eq!(classify_runtime_locale("C"), None);
    assert_eq!(classify_runtime_locale("POSIX"), None);
    assert_eq!(classify_runtime_locale("C.UTF-8"), None);
    assert_eq!(classify_runtime_locale("zh_CN.UTF-8"), Some("zh-CN"));
    assert_eq!(
        classify_runtime_locale("\"zh_CN.UTF-8@currency=CNY\""),
        Some("zh-CN")
    );
    assert_eq!(classify_runtime_locale("zh-Hans-CN"), Some("zh-CN"));
    assert_eq!(classify_runtime_locale("en_US.UTF-8"), Some("en"));
    assert_eq!(classify_runtime_locale("fr_FR.UTF-8"), Some("en"));
}
