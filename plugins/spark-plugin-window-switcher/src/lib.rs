//! Fuzzy-find an open window across app name + window title and focus it.

#![cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]

mod rank;
mod score;

#[cfg(test)]
mod tests;

use spark_plugin_guest::{
    ActionOutcome, HostApi, PluginInfo, QueryInput, ResultItem, SparkGuestPlugin, WasmHost,
};

struct WindowSwitcherPlugin;

impl SparkGuestPlugin for WindowSwitcherPlugin {
    fn info() -> PluginInfo {
        PluginInfo {
            id: "window-switcher".into(),
            name: "Window Switcher".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            description: "Jump to any open window by title or app name".into(),
            default_trigger: "win".into(),
            icon_key: "display".into(),
            accent_hex: "#0A84FF".into(),
            placeholder: "Switch to any open window...".into(),
        }
    }

    fn query(input: QueryInput) -> Result<Vec<ResultItem>, String> {
        query_with(&WasmHost, input)
    }

    fn execute(action_id: String, payload: String) -> Result<ActionOutcome, String> {
        execute_with(&WasmHost, &action_id, &payload)
    }
}

pub(crate) fn query_with(
    host: &(impl HostApi + ?Sized),
    input: QueryInput,
) -> Result<Vec<ResultItem>, String> {
    if host.is_canceled() {
        return Ok(Vec::new());
    }
    let windows = host.ax_list_windows()?;
    if host.is_canceled() {
        return Ok(Vec::new());
    }
    Ok(rank::rank(&windows, &input.terms, input.limit))
}

pub(crate) fn execute_with(
    host: &(impl HostApi + ?Sized),
    action_id: &str,
    payload: &str,
) -> Result<ActionOutcome, String> {
    if host.is_canceled() {
        return Err("cancelled".into());
    }
    if action_id != "focus" {
        return Err(format!("unsupported window action `{action_id}`"));
    }
    let target = rank::decode(payload).ok_or_else(|| "invalid window target".to_owned())?;
    host.ax_focus_window(target.pid, &target.title, target.window_id)?;
    let display = score::truncate_utf8_chars(&target.title, 64);
    Ok(ActionOutcome {
        close_launcher: true,
        toast: Some(format!("Switched to {display}")),
        copy_text: None,
        open_url: None,
        replace_query: None,
        refresh_results: false,
    })
}

spark_plugin_guest::export_spark_plugin!(WindowSwitcherPlugin);
