//! Portable launcher preferences stored at `<config_dir>/preferences.json`.
//!
//! The filename is already on the WebDAV sync allowlist. Loading a missing or
//! corrupt file falls back to defaults and does not rewrite it. Saves replace
//! the file by writing `preferences.json.tmp` and renaming it into place.

use std::fs::{self, File};
use std::io::Write;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::Context;
use serde::{Deserialize, Serialize};

const FILE_NAME: &str = "preferences.json";
static DISPLAY_ZH: AtomicBool = AtomicBool::new(false);

/// Updates the process-wide display locale used by localized system commands and settings.
pub fn set_display_locale(locale: &str) {
    let resolved = match normalize_locale(locale) {
        "system" => detect_system_locale(),
        other => other,
    };
    DISPLAY_ZH.store(resolved == "zh-CN", Ordering::Relaxed);
    crate::i18n::set_locale(resolved);
}

/// Returns true when user-facing system items should prefer Simplified Chinese titles.
pub fn is_zh_display_locale() -> bool {
    DISPLAY_ZH.load(Ordering::Relaxed)
}

fn default_theme() -> String {
    "system".to_owned()
}

fn default_locale() -> String {
    "system".to_owned()
}

fn default_true() -> bool {
    true
}

/// Theme, language, Vim mode, and update checks for the launcher.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppPreferences {
    /// `"system"`, `"light"`, or `"dark"`.
    #[serde(default = "default_theme")]
    pub theme: String,
    /// `"system"`, `"en"`, or `"zh-CN"`.
    #[serde(default = "default_locale")]
    pub locale: String,
    /// Vim-style result navigation. Defaults to on.
    #[serde(default = "default_true")]
    pub vim_mode: bool,
    /// Check for updates on launch. Defaults to on.
    #[serde(default = "default_true")]
    pub auto_check_updates: bool,
    /// Launch Spark automatically in the background at OS login. Defaults to off.
    #[serde(default)]
    pub launch_at_login: bool,
}

impl Default for AppPreferences {
    fn default() -> Self {
        Self {
            theme: default_theme(),
            locale: default_locale(),
            vim_mode: default_true(),
            auto_check_updates: default_true(),
            launch_at_login: false,
        }
    }
}

impl AppPreferences {
    /// Read `preferences.json` from `config_dir`.
    ///
    /// Missing and unreadable files, including corrupt JSON, return
    /// [`AppPreferences::default`] and leave the directory untouched.
    pub fn load_or_default(config_dir: &Path) -> Self {
        let path = config_dir.join(FILE_NAME);
        let Ok(bytes) = fs::read(&path) else {
            return Self::default();
        };
        serde_json::from_slice(&bytes).unwrap_or_default()
    }

    /// Atomically replace `preferences.json` in `config_dir`.
    pub fn save(&self, config_dir: &Path) -> anyhow::Result<()> {
        if !config_dir.as_os_str().is_empty() {
            fs::create_dir_all(config_dir).with_context(|| {
                format!("create preferences directory {}", config_dir.display())
            })?;
        }
        let path = config_dir.join(FILE_NAME);
        let mut text = serde_json::to_string_pretty(self).context("encode preferences.json")?;
        if !text.ends_with('\n') {
            text.push('\n');
        }
        atomic_write(&path, text.as_bytes())
    }

    /// Locale the UI should use. `"system"` follows the OS; anything else is
    /// passed through [`normalize_locale`].
    pub fn effective_locale(&self) -> &'static str {
        match normalize_locale(&self.locale) {
            "system" => detect_system_locale(),
            locale => locale,
        }
    }
}

/// Map a locale tag to `"system"`, `"en"`, or `"zh-CN"`.
///
/// `"zh"`, `"zh_CN"`, `"zh-Hans"`, and other Chinese tags become `"zh-CN"`.
/// `"en-US"` and other English tags become `"en"`. Blank input stays `"system"`.
pub fn normalize_locale(raw: &str) -> &'static str {
    let tag = locale_tag(raw);
    if tag.is_empty() || tag == "system" {
        return "system";
    }
    if is_chinese(&tag) { "zh-CN" } else { "en" }
}

/// Best supported locale for this process: `"zh-CN"` or `"en"`.
///
/// Checks `LC_ALL`, then `LC_MESSAGES`, then `LANG`. On macOS, an unset or
/// POSIX `C` locale falls through to the `AppleLocale` preference.
pub fn detect_system_locale() -> &'static str {
    for key in ["LC_ALL", "LC_MESSAGES", "LANG"] {
        if let Ok(value) = std::env::var(key)
            && let Some(locale) = classify_runtime_locale(&value)
        {
            return locale;
        }
    }
    #[cfg(target_os = "macos")]
    if let Some(value) = apple_locale()
        && let Some(locale) = classify_runtime_locale(&value)
    {
        return locale;
    }
    "en"
}

fn classify_runtime_locale(raw: &str) -> Option<&'static str> {
    let tag = locale_tag(raw);
    if tag.is_empty() || tag == "c" || tag == "posix" {
        return None;
    }
    Some(if is_chinese(&tag) { "zh-CN" } else { "en" })
}

fn locale_tag(raw: &str) -> String {
    let trimmed = raw.trim().trim_matches(|ch| ch == '"' || ch == '\'');
    let head = trimmed.split(['.', '@']).next().unwrap_or("");
    head.replace('_', "-").to_ascii_lowercase()
}

fn is_chinese(tag: &str) -> bool {
    tag == "zh" || tag.starts_with("zh-")
}

#[cfg(target_os = "macos")]
fn apple_locale() -> Option<String> {
    let output = std::process::Command::new("/usr/bin/defaults")
        .args(["read", "-g", "AppleLocale"])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8(output.stdout).ok()?;
    let trimmed = text.trim().trim_matches('"');
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_owned())
    }
}

fn atomic_write(path: &Path, bytes: &[u8]) -> anyhow::Result<()> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)
            .with_context(|| format!("create directory {}", parent.display()))?;
    }
    let mut temporary_name = path
        .file_name()
        .context("preferences path has no file name")?
        .to_os_string();
    temporary_name.push(".tmp");
    let temporary = path.with_file_name(temporary_name);
    let write_result = (|| -> anyhow::Result<()> {
        let mut file =
            File::create(&temporary).with_context(|| format!("create {}", temporary.display()))?;
        file.write_all(bytes)
            .with_context(|| format!("write {}", temporary.display()))?;
        file.sync_all()
            .with_context(|| format!("sync {}", temporary.display()))?;
        Ok(())
    })();
    if let Err(err) = write_result {
        let _ = fs::remove_file(&temporary);
        return Err(err);
    }
    if let Err(err) = fs::rename(&temporary, path) {
        let _ = fs::remove_file(&temporary);
        return Err(err).with_context(|| format!("replace {}", path.display()));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_preferences_use_defaults_and_do_not_create_a_file() {
        let dir = tempfile::tempdir().expect("tempdir");
        let loaded = AppPreferences::load_or_default(dir.path());
        assert_eq!(loaded, AppPreferences::default());
        assert_eq!(loaded.theme, "system");
        assert_eq!(loaded.locale, "system");
        assert!(loaded.vim_mode);
        assert!(loaded.auto_check_updates);
        assert!(!loaded.launch_at_login);
        assert!(!dir.path().join(FILE_NAME).exists());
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
            vim_mode: false,
            auto_check_updates: false,
            launch_at_login: true,
        };
        prefs.save(&config_dir).expect("save");
        let path = config_dir.join(FILE_NAME);
        assert!(path.is_file());
        assert!(!config_dir.join("preferences.json.tmp").exists());
        let text = fs::read_to_string(&path).expect("read");
        assert!(text.ends_with('\n'));
        let raw_json: serde_json::Value = serde_json::from_str(&text).expect("valid json");
        assert_eq!(raw_json["theme"], "dark");
        assert_eq!(raw_json["locale"], "zh-CN");
        assert_eq!(raw_json["vim_mode"], false);
        assert_eq!(raw_json["auto_check_updates"], false);
        assert_eq!(raw_json["launch_at_login"], true);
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
        assert!(!dir.path().join("preferences.json.tmp").exists());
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
        assert!(!loaded.vim_mode);
        assert!(loaded.auto_check_updates);
        assert!(!loaded.launch_at_login);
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
    }

    #[test]
    fn corrupt_preferences_fall_back_without_overwrite() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join(FILE_NAME);
        fs::write(&path, "{").expect("write");
        assert_eq!(
            AppPreferences::load_or_default(dir.path()),
            AppPreferences::default()
        );
        assert_eq!(fs::read(&path).expect("read"), b"{");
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
}
