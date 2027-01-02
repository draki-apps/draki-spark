use super::{BrowserSourceCard, PluginCard, SnippetCard, install, map_browser_source, map_snippet};
use anyhow::Context;
use draki_runtime::{ThemeMessage, WindowOpenOptions};
use std::path::Path;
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
    pub password_saved: bool,
    pub remote_path: String,
    pub auto_sync: bool,
    pub allow_insecure_http: bool,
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
    pub allow_insecure_http: bool,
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
pub fn settings_open_options() -> WindowOpenOptions {
    WindowOpenOptions::new("settings")
        .route("/settings")
        .title("Spark Settings")
        .size(760.0, 520.0)
        .decorations(false)
        .transparent_titlebar(true)
        .resizable(true)
        .always_on_top(false)
        .focus_if_exists(true)
}
pub fn open_settings() {
    open_settings_for(
        crate::session_mode::SessionPolicy::from_env().keep_launcher_open_with_settings,
    );
}
fn open_settings_for(headless: bool) {
    nav::reset_settings_nav();
    if let Some(handle) = super::current_app_handle() {
        let _ = handle.open_window(settings_open_options());
    }
    if !headless {
        super::hide_launcher();
    }
}
pub fn close_settings() {
    close_settings_for(
        crate::session_mode::SessionPolicy::from_env().keep_launcher_open_with_settings,
    );
}
fn close_settings_for(headless: bool) {
    if let Some(handle) = super::current_app_handle() {
        let _ = handle.close_window("settings");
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
    resolve_effective_locale(
        &load_locale_pref(),
        crate::session_mode::SessionPolicy::from_env().lock_system_locale_to_english,
    )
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
    spark_core::set_display_locale(&effective);
    super::emit_host_event("locale-changed", &effective);
    super::emit_host_config_changed();
    Ok((saved, effective))
}
pub fn current_hotkey_view() -> super::HotkeyView {
    let mut view = install().hotkey_view();
    if let Some(alert) = crate::hotkey_backend::active_registration_alert()
        && !view.hotkey_guidance.contains("Registration issue:")
    {
        view.hotkey_guidance = format!("{alert} {}", view.hotkey_guidance);
    }
    view
}
pub fn github_token_saved() -> bool {
    super::has_github_token()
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
pub fn import_vscode_snippets(path: &Path) -> anyhow::Result<spark_core::SnippetImportReport> {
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
    mutate_preferences_in(&super::spark_config_dir(), update)
}

pub(super) fn mutate_preferences_in(
    dir: &Path,
    update: impl FnOnce(&mut serde_json::Map<String, serde_json::Value>),
) -> anyhow::Result<()> {
    use std::io::Write;
    use std::sync::atomic::{AtomicU64, Ordering};
    const MAX_PREFERENCES_BYTES: u64 = 1024 * 1024;
    static PREF_TMP_SEQ: AtomicU64 = AtomicU64::new(1);

    std::fs::create_dir_all(dir).context("create spark config dir")?;
    let path = dir.join(super::PREFERENCES_FILE);
    if std::fs::symlink_metadata(&path).is_ok_and(|meta| meta.file_type().is_symlink()) {
        anyhow::bail!("refusing to write preferences through symlink");
    }
    let mut value = std::fs::symlink_metadata(&path)
        .ok()
        .filter(|meta| meta.file_type().is_file() && meta.len() <= MAX_PREFERENCES_BYTES)
        .and_then(|_| std::fs::read(&path).ok())
        .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
        .filter(|value| value.is_object())
        .unwrap_or_else(|| serde_json::json!({}));
    let Some(prefs) = value.as_object_mut() else {
        anyhow::bail!("preferences.json is not an object");
    };
    update(prefs);
    let bytes = serde_json::to_vec_pretty(&value).context("encode preferences.json")?;
    let seq = PREF_TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp = path.with_extension(format!("json.{}.{seq}.tmp", std::process::id()));
    let write_res = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&tmp)
        .and_then(|mut file| file.write_all(&bytes).and_then(|()| file.flush()));
    if let Err(err) = write_res {
        let _ = std::fs::remove_file(&tmp);
        return Err(err).context("write preferences.json");
    }
    if let Err(err) = std::fs::rename(&tmp, &path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(err).context("write preferences.json");
    }
    Ok(())
}

fn map_quicklink(entry: spark_core::QuicklinkEntry) -> QuicklinkCard {
    QuicklinkCard {
        id: entry.id,
        name: entry.name,
        keyword: entry.keyword,
        url_template: entry.url_template,
    }
}

mod autostart;
mod nav;
mod permissions;
mod webdav;

#[cfg(test)]
pub(crate) use autostart::ClearAutostartGuard;
pub use autostart::{
    AutostartToggleError, AutostartView, autostart_plugin, load_autostart_view,
    set_autostart_enabled,
};
#[allow(unused_imports)]
pub(crate) use autostart::{load_autostart_view_with, set_autostart_enabled_with};
pub use nav::{
    current_help_titles, current_settings_tab, navigate_settings, save_help_titles,
    save_settings_tab, set_return_to_help_index, settings_sidebar_counts,
    take_return_to_help_index,
};
pub use permissions::{OsPermissionView, list_os_permissions, request_os_permission};
pub use webdav::{
    HostSecretBackend, InMemoryHostSecretBackend, clear_webdav_config, load_webdav_config,
    reload_index_async, save_webdav_config, webdav_pull_async, webdav_push_async,
    webdav_test_async,
};
pub(in crate::runtime_bridge) use webdav::{active_secret_backend, resolve_service};

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_secrets;
