//! Portable launcher preferences stored at `<config_dir>/preferences.json`.
//!
//! The filename is on the WebDAV sync allowlist. Loading a missing or corrupt
//! file falls back to defaults without rewriting `preferences.json`, while
//! snapshotting corrupt payloads to `preferences.json.corrupt`. Saves replace
//! the target atomically via a unique `create_new` temp file and `rename`.

mod io;

use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::Context;
use serde::{Deserialize, Deserializer, Serialize};

use io::{
    BoundedRead, atomic_write, backup_corrupt_bytes, backup_existing_if_corrupt, read_bounded,
};

pub(crate) const FILE_NAME: &str = "preferences.json";
pub(crate) const CORRUPT_BACKUP_FILE_NAME: &str = "preferences.json.corrupt";
pub(crate) const MAX_PREFERENCES_BYTES: usize = 64 * 1024;

/// Minimum allowed `max_results` preference value.
pub const MIN_MAX_RESULTS: usize = 5;
/// Default `max_results` preference value.
pub const DEFAULT_MAX_RESULTS: usize = 50;
/// Maximum allowed `max_results` preference value.
pub const MAX_MAX_RESULTS: usize = 200;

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

const fn default_max_results() -> usize {
    DEFAULT_MAX_RESULTS
}

const fn default_true() -> bool {
    true
}

/// Clamp `max_results` into `[MIN_MAX_RESULTS, MAX_MAX_RESULTS]`.
pub const fn clamp_max_results(value: usize) -> usize {
    if value < MIN_MAX_RESULTS {
        MIN_MAX_RESULTS
    } else if value > MAX_MAX_RESULTS {
        MAX_MAX_RESULTS
    } else {
        value
    }
}

/// Normalize a theme string into `"system"`, `"light"`, or `"dark"`.
pub fn normalize_theme(raw: &str) -> &'static str {
    match raw.trim().to_ascii_lowercase().as_str() {
        "light" => "light",
        "dark" => "dark",
        _ => "system",
    }
}

fn deserialize_clamped_max_results<'de, D>(deserializer: D) -> Result<usize, D::Error>
where
    D: Deserializer<'de>,
{
    let value = serde_json::Value::deserialize(deserializer)?;
    let resolved = match value {
        serde_json::Value::Number(num) => {
            if let Some(u) = num.as_u64() {
                usize::try_from(u).unwrap_or(MAX_MAX_RESULTS)
            } else if let Some(i) = num.as_i64() {
                if i <= 0 {
                    MIN_MAX_RESULTS
                } else {
                    usize::try_from(i).unwrap_or(MAX_MAX_RESULTS)
                }
            } else if let Some(f) = num.as_f64() {
                if !f.is_finite() || f <= 0.0 {
                    DEFAULT_MAX_RESULTS
                } else {
                    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                    let approx = f.min(MAX_MAX_RESULTS as f64) as usize;
                    approx
                }
            } else {
                DEFAULT_MAX_RESULTS
            }
        }
        _ => DEFAULT_MAX_RESULTS,
    };
    Ok(clamp_max_results(resolved))
}

/// Theme, language, result limit, Vim mode, and update checks for the launcher.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppPreferences {
    /// `"system"`, `"light"`, or `"dark"`.
    #[serde(default = "default_theme")]
    pub theme: String,
    /// `"system"`, `"en"`, or `"zh-CN"`.
    #[serde(default = "default_locale")]
    pub locale: String,
    /// Maximum search results returned per query (`5..=200`, default `50`).
    #[serde(
        default = "default_max_results",
        deserialize_with = "deserialize_clamped_max_results"
    )]
    pub max_results: usize,
    /// Vim-style result navigation. Defaults to on.
    #[serde(default = "default_true")]
    pub vim_mode: bool,
    /// Check for updates on launch. Defaults to on.
    #[serde(default = "default_true")]
    pub auto_check_updates: bool,
    /// Launch Spark automatically in the background at OS login. Defaults to off.
    #[serde(default)]
    pub launch_at_login: bool,
    /// Persist executed queries for `Ctrl+R` search and ghost autosuggestions. Defaults to on.
    #[serde(default = "default_true")]
    pub query_history_enabled: bool,
}

impl Default for AppPreferences {
    fn default() -> Self {
        Self {
            theme: default_theme(),
            locale: default_locale(),
            max_results: default_max_results(),
            vim_mode: default_true(),
            auto_check_updates: default_true(),
            launch_at_login: false,
            query_history_enabled: default_true(),
        }
    }
}

impl AppPreferences {
    /// Returns a validated copy with canonical `theme`, `locale`, and clamped `max_results`.
    #[must_use]
    pub fn sanitized(&self) -> Self {
        Self {
            theme: normalize_theme(&self.theme).to_owned(),
            locale: normalize_locale(&self.locale).to_owned(),
            max_results: clamp_max_results(self.max_results),
            vim_mode: self.vim_mode,
            auto_check_updates: self.auto_check_updates,
            launch_at_login: self.launch_at_login,
            query_history_enabled: self.query_history_enabled,
        }
    }

    /// Read `preferences.json` from `config_dir` with a bounded 64 KiB read cap.
    ///
    /// Missing files return [`AppPreferences::default`] without creating any files.
    /// Corrupt or oversized payloads snapshot up to 64 KiB into `preferences.json.corrupt`
    /// without overwriting `preferences.json`, then return [`AppPreferences::default`].
    pub fn load_or_default(config_dir: &Path) -> Self {
        let path = config_dir.join(FILE_NAME);
        let bytes = match read_bounded(&path, MAX_PREFERENCES_BYTES) {
            BoundedRead::MissingOrUnreadable => return Self::default(),
            BoundedRead::Oversized(prefix) => {
                backup_corrupt_bytes(config_dir, &prefix);
                return Self::default();
            }
            BoundedRead::Loaded(bytes) => bytes,
        };
        match serde_json::from_slice::<Self>(&bytes) {
            Ok(prefs) => prefs.sanitized(),
            Err(_) => {
                backup_corrupt_bytes(config_dir, &bytes);
                Self::default()
            }
        }
    }

    /// Atomically replace `preferences.json` in `config_dir` after sanitizing values.
    ///
    /// If an existing `preferences.json` contains corrupt JSON, a bounded backup is
    /// written to `preferences.json.corrupt` before the atomic rename replaces it.
    pub fn save(&self, config_dir: &Path) -> anyhow::Result<()> {
        if !config_dir.as_os_str().is_empty() {
            fs::create_dir_all(config_dir).with_context(|| {
                format!("create preferences directory {}", config_dir.display())
            })?;
        }
        let path = config_dir.join(FILE_NAME);
        backup_existing_if_corrupt(config_dir, &path);

        let sanitized = self.sanitized();
        let mut text =
            serde_json::to_string_pretty(&sanitized).context("encode preferences.json")?;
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
pub fn normalize_locale(raw: &str) -> &'static str {
    let tag = locale_tag(raw);
    if tag.is_empty() || tag == "system" {
        return "system";
    }
    if is_chinese(&tag) { "zh-CN" } else { "en" }
}

/// Best supported locale for this process: `"zh-CN"` or `"en"`.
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
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

#[cfg(test)]
mod tests;
