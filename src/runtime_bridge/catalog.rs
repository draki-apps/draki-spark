use std::path::PathBuf;

use anyhow::Context;
use spark_core::HotkeySetupManager;

#[path = "github_secrets.rs"]
mod github_secrets;

use super::PluginCard;
#[cfg(test)]
use super::browse::*;
use super::launcher::*;
use super::mapping::*;
use super::runtime::*;
use super::settings_host::{active_secret_backend, resolve_service};
use super::triggers::*;
use super::types::*;

pub use super::settings_host::{
    HostSecretBackend, InMemoryHostSecretBackend, OsPermissionView, list_os_permissions,
    request_os_permission,
};
pub(crate) use github_secrets::{
    clear_github_token_with, has_github_token_with, save_github_token_with,
};

/// OS secret-store service namespace for the GitHub plugin PAT.
pub const GITHUB_SECRET_SERVICE: &str = "dev.draki.spark.plugin.github";
/// OS secret-store account key for the GitHub plugin PAT.
pub const GITHUB_SECRET_ACCOUNT: &str = "github_token";

pub fn toggle_plugin(id: &str, enabled: bool) -> anyhow::Result<Vec<PluginCard>> {
    let runtime = install();
    runtime
        .hub
        .set_enabled(id, enabled, Some(&runtime.engine))?;
    emit_host_config_changed();
    Ok(runtime.hub.list_cards())
}
pub fn toggle_browser_source(id: &str, enabled: bool) -> anyhow::Result<Vec<BrowserSourceCard>> {
    let runtime = install();
    let cards = runtime
        .hub
        .set_browser_source_enabled(id, enabled)?
        .into_iter()
        .map(map_browser_source)
        .collect();
    emit_host_config_changed();
    Ok(cards)
}
pub fn save_snippet(
    id: Option<String>,
    name: String,
    keywords: Vec<String>,
    body: String,
) -> anyhow::Result<Vec<SnippetCard>> {
    let runtime = install();
    let cards = runtime
        .hub
        .upsert_snippet(id, name, keywords, body)?
        .into_iter()
        .map(map_snippet)
        .collect();
    emit_host_config_changed();
    Ok(cards)
}
pub fn delete_snippet(id: &str) -> anyhow::Result<Vec<SnippetCard>> {
    let runtime = install();
    let cards = runtime
        .hub
        .delete_snippet(id)?
        .into_iter()
        .map(map_snippet)
        .collect();
    emit_host_config_changed();
    Ok(cards)
}
pub fn open_snippets_file() -> anyhow::Result<()> {
    let runtime = install();
    let path = runtime.hub.snippets_file_path();
    if !path.is_file() {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let snippets = runtime.hub.list_snippets();
        let bytes = serde_json::to_vec_pretty(&serde_json::json!({ "snippets": snippets }))
            .context("encode snippets.json")?;
        std::fs::write(&path, bytes).with_context(|| format!("write {}", path.display()))?;
    }
    runtime.open_path(&path.to_string_lossy())
}
pub fn toggle_plugin_hotkey(
    plugin_id: &str,
    enabled: bool,
) -> anyhow::Result<Vec<PluginHotkeyCard>> {
    let runtime = install();
    let mut store = lock_mutex(&runtime.plugin_hotkeys);
    let shortcut = store
        .bindings()
        .iter()
        .find(|binding| binding.plugin_id == plugin_id)
        .map(|binding| binding.shortcut.clone())
        .with_context(|| format!("unknown plugin hotkey `{plugin_id}`"))?;
    store.set_binding(plugin_id, &shortcut, enabled)?;
    Ok(store.bindings().iter().map(map_hotkey_card).collect())
}
pub fn open_keyboard_settings() -> anyhow::Result<HotkeyView> {
    HotkeySetupManager::open_macos_keyboard_settings()?;
    Ok(install().hotkey_view())
}
pub fn disable_spotlight_and_bind_cmd_space() -> anyhow::Result<HotkeyView> {
    install().with_hotkeys(|manager| {
        let status = manager.disable_macos_spotlight_hotkey()?;
        Ok(view_from_status(status))
    })
}
pub fn restore_spotlight_hotkey() -> anyhow::Result<HotkeyView> {
    install().with_hotkeys(|manager| {
        let status = manager.restore_macos_spotlight_hotkey()?;
        Ok(view_from_status(status))
    })
}
pub fn choose_custom_hotkey(shortcut: &str) -> anyhow::Result<HotkeyView> {
    install().with_hotkeys(|manager| {
        let status = manager.set_custom_hotkey(shortcut)?;
        Ok(view_from_status(status))
    })
}
pub fn dismiss_onboarding() -> anyhow::Result<HotkeyView> {
    install().with_hotkeys(|manager| {
        manager.complete_onboarding()?;
        Ok(view_from_status(manager.inspect_status()))
    })
}

fn current_github_plugin_id() -> String {
    install()
        .hub
        .wasm_host()
        .map(|host| github_plugin_id(host))
        .unwrap_or_else(|| "github".to_string())
}

fn current_token_marker() -> PathBuf {
    let runtime_marker = install().token_marker.clone();
    #[cfg(test)]
    {
        let _ = runtime_marker;
        spark_data_dir().join("github-token.present")
    }
    #[cfg(not(test))]
    {
        runtime_marker
    }
}

pub fn save_github_token(token: &str) -> anyhow::Result<()> {
    #[cfg(test)]
    isolate_test_runtime_dirs();
    let data_dir = spark_data_dir();
    let marker = current_token_marker();
    let service = resolve_service(GITHUB_SECRET_SERVICE);
    save_github_token_with(
        token,
        &data_dir,
        &marker,
        &current_github_plugin_id(),
        &service,
        active_secret_backend(),
    )?;
    emit_host_config_changed();
    Ok(())
}

pub fn clear_github_token() -> anyhow::Result<()> {
    #[cfg(test)]
    isolate_test_runtime_dirs();
    let data_dir = spark_data_dir();
    let marker = current_token_marker();
    let service = resolve_service(GITHUB_SECRET_SERVICE);
    clear_github_token_with(
        &data_dir,
        &marker,
        &current_github_plugin_id(),
        &service,
        active_secret_backend(),
    )?;
    emit_host_config_changed();
    Ok(())
}

pub fn has_github_token() -> bool {
    #[cfg(test)]
    isolate_test_runtime_dirs();
    let data_dir = spark_data_dir();
    let marker = current_token_marker();
    let service = resolve_service(GITHUB_SECRET_SERVICE);
    has_github_token_with(
        &data_dir,
        &marker,
        &current_github_plugin_id(),
        &service,
        active_secret_backend(),
    )
}

pub(in crate::runtime_bridge) const PREFERENCES_FILE: &str = "preferences.json";
pub fn load_vim_mode() -> bool {
    #[cfg(test)]
    isolate_test_runtime_dirs();
    let path = spark_config_dir().join(PREFERENCES_FILE);
    let Ok(bytes) = std::fs::read(&path) else {
        return true;
    };
    let Ok(value) = serde_json::from_slice::<serde_json::Value>(&bytes) else {
        return true;
    };
    value
        .get("vim_mode")
        .and_then(|flag| flag.as_bool())
        .unwrap_or(true)
}
pub fn save_vim_mode(enabled: bool) -> anyhow::Result<()> {
    #[cfg(test)]
    isolate_test_runtime_dirs();
    let dir = spark_config_dir();
    std::fs::create_dir_all(&dir).context("create spark config dir")?;
    let path = dir.join(PREFERENCES_FILE);
    let mut value = std::fs::read(&path)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
        .filter(|value| value.is_object())
        .unwrap_or_else(|| serde_json::json!({}));
    value["vim_mode"] = serde_json::Value::Bool(enabled);
    let bytes = serde_json::to_vec_pretty(&value).context("encode preferences.json")?;
    std::fs::write(&path, bytes).context("write preferences.json")?;
    emit_host_config_changed();
    Ok(())
}
pub(in crate::runtime_bridge) fn emit_host_event(kind: &str, payload: &str) {
    if let Some(handle) = APP_HANDLE.get() {
        let _ = handle.emit_plugin_event("spark-host", kind, payload);
    }
}
pub(in crate::runtime_bridge) fn emit_host_config_changed() {
    emit_host_event("config-changed", "");
}
pub(in crate::runtime_bridge) fn spark_config_dir() -> PathBuf {
    #[cfg(test)]
    {
        test_runtime_root().join("config")
    }
    #[cfg(not(test))]
    {
        if let Ok(override_dir) = std::env::var("SPARK_CONFIG_DIR")
            && !override_dir.trim().is_empty()
        {
            return PathBuf::from(override_dir);
        }
        dirs::config_dir()
            .unwrap_or_else(std::env::temp_dir)
            .join("spark")
    }
}
pub(in crate::runtime_bridge) fn spark_data_dir() -> PathBuf {
    #[cfg(test)]
    {
        test_runtime_root().join("data")
    }
    #[cfg(not(test))]
    {
        if let Ok(override_dir) = std::env::var("SPARK_DATA_DIR")
            && !override_dir.trim().is_empty()
        {
            return PathBuf::from(override_dir);
        }
        dirs::data_dir()
            .unwrap_or_else(spark_config_dir)
            .join("spark")
    }
}
pub fn plugin_directories() -> Vec<PathBuf> {
    let app_support_plugins = spark_data_dir().join("plugins");
    let config_plugins = spark_config_dir().join("plugins");
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let mut directories = Vec::new();
    #[cfg(not(test))]
    directories.push(
        dirs::home_dir()
            .unwrap_or_else(std::env::temp_dir)
            .join(".config")
            .join("spark")
            .join("plugins"),
    );
    directories.extend([
        config_plugins,
        app_support_plugins,
        manifest_dir.join("plugins"),
    ]);
    if let Ok(exe) = std::env::current_exe()
        && let Some(exe_dir) = exe.parent()
    {
        directories.push(exe_dir.join("plugins"));
        if let Some(contents_dir) = exe_dir.parent() {
            directories.push(contents_dir.join("Resources").join("plugins"));
            directories.push(contents_dir.join("share").join("spark").join("plugins"));
        }
    }
    let mut seen = std::collections::BTreeSet::new();
    directories.retain(|directory| {
        if !directory.is_dir() && !directory.starts_with(&manifest_dir) {
            let _ = std::fs::create_dir_all(directory);
        }
        if !directory.is_dir() {
            return false;
        }
        let key = std::fs::canonicalize(directory)
            .unwrap_or_else(|_| directory.clone())
            .to_string_lossy()
            .to_string();
        seen.insert(key)
    });
    directories
}
