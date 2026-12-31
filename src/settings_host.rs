//! Settings window, locale, updater, quicklinks, snippet import, and WebDAV sync.

use std::path::Path;

use anyhow::Context;
use draki_runtime::{ThemeMessage, WindowOpenOptions};

use super::{BrowserSourceCard, PluginCard, SnippetCard, install, map_browser_source, map_snippet};

pub type UpdateFuture = super::BoxedFuture<crate::updater::SparkUpdateState>;
pub type WebDavFuture = super::BoxedFuture<WebDavFeedback>;
pub type MessageFuture = super::BoxedFuture<String>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuicklinkCard {
    pub id: String,
    pub name: String,
    pub keyword: String,
    pub url_template: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SnippetSourceCard {
    pub id: String,
    pub label: String,
    pub path: String,
    pub file_count: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebDavView {
    pub server_url: String,
    pub username: String,
    pub password: String,
    pub remote_path: String,
    pub auto_sync: bool,
    pub last_sync_status: String,
    pub last_sync_label: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebDavDraft {
    pub server_url: String,
    pub username: String,
    pub password: String,
    pub remote_path: String,
    pub auto_sync: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebDavFeedback {
    pub ok: bool,
    pub message: String,
    pub config: WebDavView,
}

pub fn updater_plugin() -> draki_plugin_updater::UpdaterPlugin {
    install().updater.plugin()
}

pub fn updater_snapshot() -> crate::updater::SparkUpdateState {
    install().updater.snapshot()
}

pub fn check_updates_async() -> UpdateFuture {
    let runtime = install();
    let updater = std::sync::Arc::clone(&runtime.updater);
    Box::pin(async move {
        let joined = runtime
            .tokio
            .spawn(async move { updater.check_for_updates().await });
        joined.await.unwrap_or_default()
    })
}

pub fn install_update_async() -> UpdateFuture {
    let runtime = install();
    let updater = std::sync::Arc::clone(&runtime.updater);
    Box::pin(async move {
        let joined = runtime
            .tokio
            .spawn(async move { updater.download_and_install_latest().await });
        joined.await.unwrap_or_default()
    })
}

pub fn settings_open_payload() -> String {
    let options = WindowOpenOptions::new("settings")
        .route("/settings")
        .title("Spark Settings")
        .size(760.0, 520.0)
        .decorations(true)
        .transparent_titlebar(false)
        .resizable(true)
        .always_on_top(false)
        .focus_if_exists(true);
    serde_json::to_string(&options).unwrap_or_else(|_| "{}".to_string())
}

pub fn open_settings() {
    open_settings_for(integration_test_session());
}

fn open_settings_for(headless: bool) {
    if let Some(handle) = super::current_app_handle() {
        let _ = handle.emit_plugin_event("multi-window", "open", settings_open_payload());
    }
    if !headless {
        super::hide_launcher();
    }
}

pub fn close_settings() {
    close_settings_for(integration_test_session());
}

fn close_settings_for(headless: bool) {
    if let Some(handle) = super::current_app_handle() {
        let _ = handle.emit_plugin_event("multi-window", "close", r#"{"label":"settings"}"#);
    }
    if headless {
        super::show_launcher();
    }
}

pub fn load_theme_pref() -> String {
    #[cfg(test)]
    super::isolate_test_runtime_dirs();
    let prefs = spark_core::AppPreferences::load_or_default(&super::spark_config_dir());
    normalize_theme(&prefs.theme).to_string()
}

pub fn set_theme_global(pref: &str) -> String {
    #[cfg(test)]
    super::isolate_test_runtime_dirs();
    let saved = normalize_theme(pref).to_string();
    let _ = mutate_preferences(|prefs| {
        prefs.insert(
            "theme".to_string(),
            serde_json::Value::String(saved.clone()),
        );
    });
    if let Some(handle) = super::current_app_handle() {
        let message = match saved.as_str() {
            "light" => ThemeMessage::SetLight,
            "dark" => ThemeMessage::SetDark,
            _ => ThemeMessage::SetSystem,
        };
        let _ = handle.set_theme(message);
    }
    saved
}

pub fn apply_saved_theme() {
    let pref = load_theme_pref();
    if let Some(handle) = super::current_app_handle() {
        let message = match pref.as_str() {
            "light" => ThemeMessage::SetLight,
            "dark" => ThemeMessage::SetDark,
            _ => ThemeMessage::SetSystem,
        };
        let _ = handle.set_theme(message);
    }
}

pub fn load_locale_pref() -> String {
    #[cfg(test)]
    super::isolate_test_runtime_dirs();
    let prefs = spark_core::AppPreferences::load_or_default(&super::spark_config_dir());
    spark_core::normalize_locale(&prefs.locale).to_string()
}

pub fn effective_locale() -> String {
    resolve_effective_locale(&load_locale_pref(), integration_test_session())
}

fn resolve_effective_locale(pref: &str, lock_system_to_english: bool) -> String {
    if pref == "system" && lock_system_to_english {
        return "en".to_string();
    }
    if pref == "system" {
        return spark_core::detect_system_locale().to_string();
    }
    pref.to_string()
}

pub fn save_locale_pref(pref: &str) -> anyhow::Result<(String, String)> {
    #[cfg(test)]
    super::isolate_test_runtime_dirs();
    let saved = spark_core::normalize_locale(pref).to_string();
    mutate_preferences(|prefs| {
        prefs.insert(
            "locale".to_string(),
            serde_json::Value::String(saved.clone()),
        );
    })?;
    let effective = effective_locale();
    super::emit_host_event("locale-changed", &effective);
    Ok((saved, effective))
}

pub fn current_hotkey_view() -> super::HotkeyView {
    install().hotkey_view()
}

pub fn github_token_saved() -> bool {
    install().token_marker.is_file()
}

pub fn list_plugins() -> Vec<PluginCard> {
    install().hub.list_cards()
}

pub fn list_plugin_hotkeys() -> Vec<super::PluginHotkeyCard> {
    install().plugin_hotkey_cards()
}

pub fn list_browser_sources() -> Vec<BrowserSourceCard> {
    install()
        .hub
        .list_browser_sources()
        .into_iter()
        .map(map_browser_source)
        .collect()
}

pub fn list_snippets() -> Vec<SnippetCard> {
    install()
        .hub
        .list_snippets()
        .into_iter()
        .map(map_snippet)
        .collect()
}

pub fn discover_vscode_snippet_sources() -> Vec<SnippetSourceCard> {
    install()
        .hub
        .discover_vscode_snippet_sources()
        .into_iter()
        .map(|source| SnippetSourceCard {
            id: source.id,
            label: source.label,
            path: source.path.to_string_lossy().to_string(),
            file_count: source.file_count,
        })
        .collect()
}

pub fn import_vscode_snippets(
    path: &Path,
) -> anyhow::Result<spark_plugins_builtin::SnippetImportReport> {
    let report = install().hub.import_vscode_snippets(path)?;
    super::emit_host_config_changed();
    Ok(report)
}

pub fn list_quicklinks() -> Vec<QuicklinkCard> {
    install()
        .hub
        .list_quicklinks()
        .into_iter()
        .map(map_quicklink)
        .collect()
}

pub fn save_quicklink(
    id: Option<String>,
    name: String,
    keyword: String,
    url_template: String,
) -> anyhow::Result<Vec<QuicklinkCard>> {
    let cards = install()
        .hub
        .upsert_quicklink(id, name, keyword, url_template)?
        .into_iter()
        .map(map_quicklink)
        .collect();
    super::emit_host_config_changed();
    Ok(cards)
}

pub fn delete_quicklink(id: &str) -> anyhow::Result<Vec<QuicklinkCard>> {
    let cards = install()
        .hub
        .delete_quicklink(id)?
        .into_iter()
        .map(map_quicklink)
        .collect();
    super::emit_host_config_changed();
    Ok(cards)
}

pub fn open_quicklinks_file() -> anyhow::Result<()> {
    let runtime = install();
    let path = runtime.hub.quicklinks_file_path();
    if !path.is_file() {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let quicklinks = runtime.hub.list_quicklinks();
        let bytes = serde_json::to_vec_pretty(&serde_json::json!({ "quicklinks": quicklinks }))
            .context("encode quicklinks.json")?;
        std::fs::write(&path, bytes).with_context(|| format!("write {}", path.display()))?;
    }
    runtime.open_path(&path.to_string_lossy())
}

pub fn open_config_path(path: &Path) -> anyhow::Result<()> {
    install().open_path(&path.to_string_lossy())
}

pub fn load_webdav_config() -> WebDavView {
    #[cfg(test)]
    super::isolate_test_runtime_dirs();
    view_from_config(&spark_core::WebDavConfig::load_or_default(
        &super::spark_config_dir(),
    ))
}

pub fn save_webdav_config(draft: &WebDavDraft) -> anyhow::Result<WebDavView> {
    #[cfg(test)]
    super::isolate_test_runtime_dirs();
    let dir = super::spark_config_dir();
    let mut config = spark_core::WebDavConfig::load_or_default(&dir);
    config.server_url = draft.server_url.trim().to_string();
    config.username = draft.username.trim().to_string();
    config.password = draft.password.clone();
    let remote = draft.remote_path.trim();
    config.remote_path = if remote.is_empty() {
        spark_core::webdav_sync::DEFAULT_REMOTE_PATH.to_string()
    } else {
        remote.to_string()
    };
    config.auto_sync = draft.auto_sync;
    config.enabled = !config.server_url.is_empty();
    config.save(&dir)?;
    Ok(view_from_config(&config))
}

pub fn webdav_test_async() -> WebDavFuture {
    run_webdav(|dir| {
        let config = spark_core::WebDavConfig::load_or_default(&dir);
        let secret = config.password.clone();
        let client = spark_core::WebDavClient::new(config)?;
        let report = client.test_connection()?;
        Ok(redact_secret(&report.message, &secret))
    })
}

pub fn webdav_push_async() -> WebDavFuture {
    run_webdav(|dir| {
        let secret = spark_core::WebDavConfig::load_or_default(&dir).password;
        let outcome = spark_core::push_and_record(&dir)?;
        Ok(redact_secret(&outcome.message, &secret))
    })
}

pub fn webdav_pull_async() -> WebDavFuture {
    let runtime = install();
    Box::pin(async move {
        let joined = runtime.tokio.spawn_blocking(|| {
            let dir = super::spark_config_dir();
            let secret = spark_core::WebDavConfig::load_or_default(&dir).password;
            match spark_core::pull_and_record(&dir) {
                Ok(outcome) => (true, redact_secret(&outcome.message, &secret)),
                Err(err) => (false, redact_secret(&format!("{err:#}"), &secret)),
            }
        });
        let (ok, message) = joined
            .await
            .unwrap_or((false, "WebDAV task stopped".to_string()));
        if ok {
            reload_after_webdav_pull(&runtime);
        }
        WebDavFeedback {
            ok,
            message,
            config: load_webdav_config(),
        }
    })
}

fn reload_after_webdav_pull(runtime: &super::SparkRuntime) {
    runtime.hub.reload_from_disk(&runtime.engine);
    let dir = super::spark_config_dir();
    *super::lock_mutex(&runtime.hotkeys) = spark_core::HotkeySetupManager::load_or_default(&dir);
    *super::lock_mutex(&runtime.plugin_hotkeys) =
        spark_core::PluginHotkeyStore::load_or_default(&dir);
    let theme = load_theme_pref();
    let _ = set_theme_global(&theme);
    super::emit_host_event("locale-changed", &effective_locale());
    super::emit_host_config_changed();
}

pub fn reload_index_async() -> MessageFuture {
    let runtime = install();
    Box::pin(async move {
        let task = std::sync::Arc::clone(&runtime);
        let joined = runtime.tokio.spawn_blocking(move || {
            task.engine.reload_apps();
        });
        if joined.await.is_err() {
            return "Could not reload the application index".to_string();
        }
        super::emit_host_config_changed();
        "Application index reloaded".to_string()
    })
}

fn run_webdav(
    operation: impl FnOnce(std::path::PathBuf) -> anyhow::Result<String> + Send + 'static,
) -> WebDavFuture {
    let runtime = install();
    Box::pin(async move {
        let joined = runtime.tokio.spawn_blocking(move || {
            let dir = super::spark_config_dir();
            let secret = spark_core::WebDavConfig::load_or_default(&dir).password;
            match operation(dir) {
                Ok(message) => (true, redact_secret(&message, &secret)),
                Err(err) => (false, redact_secret(&format!("{err:#}"), &secret)),
            }
        });
        let (ok, message) = joined
            .await
            .unwrap_or((false, "WebDAV task stopped".to_string()));
        WebDavFeedback {
            ok,
            message,
            config: load_webdav_config(),
        }
    })
}

fn map_quicklink(entry: spark_plugins_builtin::QuicklinkEntry) -> QuicklinkCard {
    QuicklinkCard {
        id: entry.id,
        name: entry.name,
        keyword: entry.keyword,
        url_template: entry.url_template,
    }
}

fn view_from_config(config: &spark_core::WebDavConfig) -> WebDavView {
    WebDavView {
        server_url: config.server_url.clone(),
        username: config.username.clone(),
        password: config.password.clone(),
        remote_path: config.remote_path.clone(),
        auto_sync: config.auto_sync,
        last_sync_status: config.last_sync_status.clone().unwrap_or_default(),
        last_sync_label: config
            .last_sync_ms
            .map(format_unix_ms)
            .unwrap_or_else(|| "Never".to_string()),
    }
}

fn redact_secret(message: &str, secret: &str) -> String {
    if secret.chars().count() < 3 {
        return message.to_string();
    }
    message.replace(secret, "[REDACTED]")
}

fn integration_test_session() -> bool {
    devtools_session() || headless_test_session()
}

fn devtools_session() -> bool {
    std::env::var_os("DRAKI_DEVTOOLS").is_some()
}

fn headless_test_session() -> bool {
    std::env::var_os("SPARK_HEADLESS_TEST").is_some()
}

fn normalize_theme(raw: &str) -> &'static str {
    match raw.trim().to_ascii_lowercase().as_str() {
        "light" => "light",
        "dark" => "dark",
        _ => "system",
    }
}

fn mutate_preferences(
    update: impl FnOnce(&mut serde_json::Map<String, serde_json::Value>),
) -> anyhow::Result<()> {
    let dir = super::spark_config_dir();
    std::fs::create_dir_all(&dir).context("create spark config dir")?;
    let path = dir.join(super::PREFERENCES_FILE);
    let mut value = std::fs::read(&path)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
        .filter(|value| value.is_object())
        .unwrap_or_else(|| serde_json::json!({}));
    let Some(prefs) = value.as_object_mut() else {
        anyhow::bail!("preferences.json is not an object");
    };
    update(prefs);
    let bytes = serde_json::to_vec_pretty(&value).context("encode preferences.json")?;
    std::fs::write(&path, bytes).context("write preferences.json")?;
    Ok(())
}

fn format_unix_ms(ms: i64) -> String {
    let secs = ms.div_euclid(1000);
    let days = secs.div_euclid(86_400);
    let tod = secs.rem_euclid(86_400) as u64;
    let hour = tod / 3600;
    let minute = (tod % 3600) / 60;
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let year_base = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if month <= 2 { year_base + 1 } else { year_base };
    format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02} UTC")
}

#[cfg(test)]
mod tests {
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
        assert_eq!(value["decorations"], true);
        assert_eq!(value["resizable"], true);
        assert_eq!(value["alwaysOnTop"], false);
        assert_eq!(value["focusIfExists"], true);
    }

    #[test]
    fn locale_roundtrip_preserves_unknown_keys_and_locks_system_under_devtools() {
        let _guard = super::super::launcher_test_guard();
        let path = super::super::spark_config_dir().join("preferences.json");
        let _ = std::fs::remove_file(&path);
        assert_eq!(load_locale_pref(), "system");
        std::fs::create_dir_all(super::super::spark_config_dir()).unwrap();
        std::fs::write(&path, br#"{"theme":"dark","extra":1}"#).unwrap();
        let (saved, effective) = save_locale_pref("zh_CN").unwrap();
        assert_eq!(saved, "zh-CN");
        assert_eq!(effective, "zh-CN");
        assert_eq!(load_locale_pref(), "zh-CN");
        assert_eq!(effective_locale(), "zh-CN");
        let stored: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(stored["theme"], "dark");
        assert_eq!(stored["extra"], 1);
        assert_eq!(stored["locale"], "zh-CN");

        let (saved, effective) = save_locale_pref("system").unwrap();
        assert_eq!(saved, "system");
        assert_eq!(load_locale_pref(), "system");
        assert_eq!(effective, effective_locale());
        assert_eq!(resolve_effective_locale("system", true), "en");
        assert_eq!(resolve_effective_locale(&load_locale_pref(), true), "en");
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn theme_save_preserves_vim_mode_and_webdav_password_stays_out_of_status() {
        let _guard = super::super::launcher_test_guard();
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
        let status = redact_secret("login failed for pw-sample", "pw-sample");
        assert_eq!(status, "login failed for [REDACTED]");
        assert!(!status.contains("pw-sample"));
        super::super::save_vim_mode(true).unwrap();
        assert!(super::super::load_vim_mode());
        let _ = std::fs::remove_file(super::super::spark_config_dir().join("webdav.json"));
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
}
