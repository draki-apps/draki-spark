//! Frontmost-window layout presets with cross-OS permission diagnostics.

#![cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]

mod catalog;
mod presets;

#[cfg(test)]
mod tests;

use spark_plugin_guest::{
    ActionOutcome, HostApi, PluginInfo, QueryInput, ResultItem, SparkGuestPlugin, WasmHost,
};

const MACOS_AX_SETTINGS_URL: &str =
    "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility";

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
            placeholder: "Left half, quarters (tl/br), thirds, center, max, next display...".into(),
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
    if action_id == "open-ax-settings" {
        return Ok(ActionOutcome {
            close_launcher: true,
            toast: Some("Opening macOS Accessibility Settings".into()),
            copy_text: None,
            open_url: Some(MACOS_AX_SETTINGS_URL.into()),
            replace_query: None,
            refresh_results: false,
        });
    }
    let preset = catalog::resolve(action_id, payload)
        .ok_or_else(|| format!("unsupported window action `{action_id}`"))?;
    let ctx = host.get_context()?;
    let pid = ctx
        .frontmost_pid
        .ok_or_else(|| missing_frontmost_hint(&ctx.os))?;
    host.ax_apply_preset(pid, preset.id)
        .map_err(|err| format_layout_error(&err, &ctx.os))?;
    Ok(ActionOutcome {
        close_launcher: true,
        toast: Some(catalog::toast(preset)),
        copy_text: None,
        open_url: None,
        replace_query: None,
        refresh_results: false,
    })
}

pub(crate) fn missing_frontmost_hint(os: &str) -> String {
    if os.eq_ignore_ascii_case("linux") {
        "no frontmost window detected — focus an application window first (Wayland compositors may restrict active-window inspection without a shell extension)".to_owned()
    } else {
        "no frontmost window detected — focus a target application window before running a layout action".to_owned()
    }
}

pub(crate) fn format_layout_error(err: &str, os: &str) -> String {
    let lower = err.to_ascii_lowercase();
    if lower.contains("untrusted") || lower.contains("accessibility") || lower.contains("ax denied")
    {
        return format!(
            "Accessibility permission required — grant Spark access in System Settings › Privacy & Security › Accessibility ({err})"
        );
    }
    if lower.contains("wayland")
        || lower.contains("org.gnome.shell.eval")
        || (os.eq_ignore_ascii_case("linux") && lower.contains("unsupported"))
    {
        return format!(
            "Wayland compositor restricts window management — enable a GNOME Shell window extension, use native compositor tiling shortcuts, or switch to an X11 session ({err})"
        );
    }
    if lower.contains("unsupported") {
        return format!(
            "Window layout control is restricted on this session — check desktop accessibility or compositor permissions ({err})"
        );
    }
    err.to_owned()
}

spark_plugin_guest::export_spark_plugin!(WindowManagerPlugin);
