//! Live inline cross-platform system controls (macOS, Linux GNOME, and Windows).

#![cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]

mod apply_cmd;
mod controls;
mod items;
mod linux;
mod linux_extra;
mod macos_extra;
mod run;
mod windows;
mod windows_extra;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_cross;
#[cfg(test)]
mod tests_daily;

use spark_plugin_guest::{
    ActionOutcome, HostApi, PluginInfo, QueryInput, ResultItem, SparkGuestPlugin, WasmHost,
};

use controls::{HostOs, detect_os};

struct OsSystemPlugin;

impl SparkGuestPlugin for OsSystemPlugin {
    fn info() -> PluginInfo {
        PluginInfo {
            id: "os-system".into(),
            name: "System".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            description:
                "Appearance, Wi-Fi, Bluetooth, audio, mic, media, Focus, Dock, Finder, and keep-awake controls"
                    .into(),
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
    let Some(os) = detect_os(&ctx.os) else {
        return Ok(Vec::new());
    };
    let trigger = input
        .trigger
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty());
    if trigger.is_some_and(|trigger| !trigger.eq_ignore_ascii_case("sys")) {
        return Ok(Vec::new());
    }
    let controls = controls::relevant_for_os(os, &input.terms, trigger.is_some());
    if controls.is_empty() {
        return Ok(Vec::new());
    }
    let snap = match os {
        HostOs::Macos => run::snapshot(host, &controls)?,
        HostOs::Linux => linux::snapshot(host, &controls)?,
        HostOs::Windows => windows::snapshot(host, &controls)?,
    };
    if host.is_canceled() {
        return Ok(Vec::new());
    }
    Ok(items::build_for_os(os, &controls, &snap, input.limit))
}

pub(crate) fn execute_with(
    host: &(impl HostApi + ?Sized),
    action_id: &str,
    payload: &str,
) -> Result<ActionOutcome, String> {
    if host.is_canceled() {
        return Err("cancelled".into());
    }
    let ctx = host.get_context()?;
    let os = detect_os(&ctx.os).ok_or_else(|| format!("unsupported platform `{}`", ctx.os))?;
    let toast = apply_cmd::apply_for_os(host, os, action_id, payload)?;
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
