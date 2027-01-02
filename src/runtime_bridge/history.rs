//! Runtime bridge facade for persistent query history, inline ghost suggestions, and `Ctrl+R`.

use spark_core::history::{is_sensitive_trigger, looks_like_secret};
use spark_core::{
    AppPreferences, AutosuggestEngine, AutosuggestMatch, HistoryNavigator, HistorySearchHit,
    QueryHistoryEntry, search_history,
};

use super::catalog::{emit_host_config_changed, spark_config_dir};
use super::launcher::install;
use super::settings_host::mutate_preferences_in;

/// Maximum rows returned to the interactive `Ctrl+R` history search overlay.
pub const HISTORY_SEARCH_LIMIT: usize = 50;

/// Returns `true` when the active trigger or query payload represents a sensitive/secret context
/// where both recording and inline ghost autosuggestions must be suppressed.
pub fn is_sensitive_history_mode(query: &str, trigger_kind: &str) -> bool {
    let tk = trigger_kind.trim();
    if !tk.is_empty()
        && tk != "none"
        && (is_sensitive_trigger(tk) || tk.split('-').any(is_sensitive_trigger))
    {
        return true;
    }
    let trimmed = query.trim();
    if let Some(first_token) = trimmed.split_whitespace().next()
        && is_sensitive_trigger(first_token)
    {
        return true;
    }
    looks_like_secret(trimmed)
}

/// Loads `query_history_enabled` from `preferences.json` and synchronizes the live store flag.
pub fn load_query_history_enabled() -> bool {
    #[cfg(test)]
    super::isolate_test_runtime_dirs();
    let enabled = AppPreferences::load_or_default(&spark_config_dir()).query_history_enabled;
    install().query_history.set_enabled(enabled);
    enabled
}

/// Persists `query_history_enabled` to `preferences.json`, updates the live store, and notifies windows.
pub fn set_query_history_enabled(enabled: bool) -> anyhow::Result<bool> {
    #[cfg(test)]
    super::isolate_test_runtime_dirs();
    mutate_preferences_in(&spark_config_dir(), |prefs| {
        prefs.insert(
            "query_history_enabled".to_string(),
            serde_json::Value::Bool(enabled),
        );
    })?;
    install().query_history.set_enabled(enabled);
    emit_host_config_changed();
    Ok(enabled)
}

/// Returns the current number of stored query history entries.
pub fn query_history_count() -> usize {
    install().query_history.len()
}

/// Clears all stored query history entries and notifies open windows.
pub fn clear_query_history() {
    install().query_history.clear();
    emit_host_config_changed();
}

/// Records an executed launcher query if history is enabled and privacy checks pass.
pub fn record_query_history(query: &str, trigger_kind: Option<&str>) -> Option<QueryHistoryEntry> {
    let tk_norm = trigger_kind.filter(|tk| !tk.trim().is_empty() && *tk != "none");
    if is_sensitive_history_mode(query, tk_norm.unwrap_or("none")) {
        return None;
    }
    install().query_history.record(query, tk_norm)
}

/// Deletes a single query history entry by row `id`.
pub fn delete_query_history_entry(id: i64) -> bool {
    install().query_history.delete(id)
}

/// Computes `< 0.1ms` inline ghost completion for `prefix` when query history is enabled.
pub fn suggest_query_history(prefix: &str) -> Option<AutosuggestMatch> {
    let runtime = install();
    if !runtime.query_history.is_enabled() {
        return None;
    }
    AutosuggestEngine::suggest(prefix, &runtime.query_history)
}

/// Steps one entry older in Zsh-style history cycling (`Alt+ArrowUp`).
pub fn step_query_history_older(nav: &mut HistoryNavigator, current_input: &str) -> Option<String> {
    let runtime = install();
    if !runtime.query_history.is_enabled() {
        return None;
    }
    nav.step_older(current_input, &runtime.query_history)
}

/// Steps one entry newer in Zsh-style history cycling (`Alt+ArrowDown`), restoring draft past 0.
pub fn step_query_history_newer(nav: &mut HistoryNavigator) -> Option<String> {
    let runtime = install();
    if !runtime.query_history.is_enabled() {
        return None;
    }
    nav.step_newer(&runtime.query_history)
}

/// Fuzzy-searches stored query history for the `Ctrl+R` reverse-search overlay.
pub fn search_query_history(filter: &str, limit: usize) -> Vec<HistorySearchHit> {
    search_history(&install().query_history, filter, limit)
}

#[cfg(test)]
pub(crate) fn test_preferences_path() -> std::path::PathBuf {
    super::isolate_test_runtime_dirs();
    spark_config_dir().join(super::PREFERENCES_FILE)
}

#[cfg(test)]
pub(crate) struct ClearQueryHistoryGuard {
    prefs_path: std::path::PathBuf,
    prior_prefs: Option<Vec<u8>>,
}

#[cfg(test)]
impl ClearQueryHistoryGuard {
    pub(crate) fn new() -> Self {
        let prefs_path = test_preferences_path();
        let prior_prefs = std::fs::read(&prefs_path).ok();
        if prefs_path.is_dir() {
            let _ = std::fs::remove_dir_all(&prefs_path);
        }
        set_query_history_enabled(true).expect("enable query history for test");
        clear_query_history_for_test();
        Self {
            prefs_path,
            prior_prefs,
        }
    }
}

#[cfg(test)]
impl Drop for ClearQueryHistoryGuard {
    fn drop(&mut self) {
        if self.prefs_path.is_dir() {
            let _ = std::fs::remove_dir_all(&self.prefs_path);
        }
        match &self.prior_prefs {
            Some(bytes) => {
                let _ = std::fs::write(&self.prefs_path, bytes);
            }
            None => {
                let _ = std::fs::remove_file(&self.prefs_path);
            }
        }
        clear_query_history_for_test();
        let _ = load_query_history_enabled();
    }
}

#[cfg(test)]
pub(crate) fn clear_query_history_for_test() {
    let runtime = install();
    runtime.query_history.set_enabled(true);
    runtime.query_history.clear();
}

#[cfg(test)]
pub(crate) fn record_query_history_at_for_test(
    query: &str,
    trigger_kind: Option<&str>,
    now_ms: i64,
) -> Option<QueryHistoryEntry> {
    let tk_norm = trigger_kind.filter(|tk| !tk.trim().is_empty() && *tk != "none");
    if is_sensitive_history_mode(query, tk_norm.unwrap_or("none")) {
        return None;
    }
    install().query_history.record_at(query, tk_norm, now_ms)
}
