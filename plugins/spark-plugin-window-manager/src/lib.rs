//! Frontmost-window layout presets.

#![cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]

mod catalog;

#[cfg(test)]
mod tests;

use spark_plugin_guest::{
    ActionOutcome, HostApi, PluginInfo, QueryInput, ResultItem, SparkGuestPlugin, WasmHost,
};

struct WindowManagerPlugin;

impl SparkGuestPlugin for WindowManagerPlugin {
    fn info() -> PluginInfo {
        PluginInfo {
            id: "window-manager".into(),
            name: "Window Management".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            description: "Snap, center, maximize, and move the frontmost window".into(),
            default_trigger: "wm".into(),
            icon_key: "display".into(),
            accent_hex: "#0A84FF".into(),
            placeholder: "Left half, right half, center, maximize, next display...".into(),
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
    let trigger = input
        .trigger
        .as_deref()
        .map(str::trim)
        .filter(|t| !t.is_empty());
    if trigger.is_some_and(|trigger| !trigger.eq_ignore_ascii_case("wm")) {
        return Ok(Vec::new());
    }
    Ok(catalog::search(
        &input.terms,
        trigger.is_some(),
        input.limit,
    ))
}

pub(crate) fn execute_with(
    host: &(impl HostApi + ?Sized),
    action_id: &str,
    payload: &str,
) -> Result<ActionOutcome, String> {
    if host.is_canceled() {
        return Err("cancelled".into());
    }
    let preset = catalog::resolve(action_id, payload)
        .ok_or_else(|| format!("unsupported window action `{action_id}`"))?;
    let pid = host
        .get_context()?
        .frontmost_pid
        .ok_or_else(|| "no frontmost window".to_owned())?;
    host.ax_apply_preset(pid, preset.id)?;
    Ok(ActionOutcome {
        close_launcher: true,
        toast: Some(catalog::toast(preset)),
        copy_text: None,
        open_url: None,
        replace_query: None,
        refresh_results: false,
    })
}

spark_plugin_guest::export_spark_plugin!(WindowManagerPlugin);
