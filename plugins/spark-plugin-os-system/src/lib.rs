//! Live inline macOS system controls.

#![cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]

mod apply_cmd;
mod controls;
mod items;
mod run;

#[cfg(test)]
mod tests;

use spark_plugin_guest::{
    ActionOutcome, HostApi, PluginInfo, QueryInput, ResultItem, SparkGuestPlugin, WasmHost,
};

struct OsSystemPlugin;

impl SparkGuestPlugin for OsSystemPlugin {
    fn info() -> PluginInfo {
        PluginInfo {
            id: "os-system".into(),
            name: "System".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            description: "Appearance, Wi-Fi, sound, Dock, Finder, and keep-awake controls".into(),
            default_trigger: "sys".into(),
            icon_key: "settings".into(),
            accent_hex: "#0A84FF".into(),
            placeholder: "Search system settings".into(),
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
    let ctx = host.get_context()?;
    if !ctx.os.eq_ignore_ascii_case("macos") {
        return Ok(Vec::new());
    }
    let trigger = input
        .trigger
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty());
    if trigger.is_some_and(|trigger| !trigger.eq_ignore_ascii_case("sys")) {
        return Ok(Vec::new());
    }
    let controls = controls::relevant(&input.terms, trigger.is_some());
    if controls.is_empty() {
        return Ok(Vec::new());
    }
    let snap = run::snapshot(host, &controls)?;
    if host.is_canceled() {
        return Ok(Vec::new());
    }
    Ok(items::build(&controls, &snap, input.limit))
}

pub(crate) fn execute_with(
    host: &(impl HostApi + ?Sized),
    action_id: &str,
    payload: &str,
) -> Result<ActionOutcome, String> {
    if host.is_canceled() {
        return Err("cancelled".into());
    }
    let toast = apply_cmd::apply(host, action_id, payload)?;
    Ok(ActionOutcome {
        close_launcher: false,
        toast: Some(toast),
        copy_text: None,
        open_url: None,
        replace_query: None,
        refresh_results: true,
    })
}

spark_plugin_guest::export_spark_plugin!(OsSystemPlugin);
