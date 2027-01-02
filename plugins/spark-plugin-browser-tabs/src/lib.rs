//! Search open browser tabs and focus the chosen one.

#![cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]

mod rank;
mod score;

#[cfg(test)]
mod tests;

use spark_plugin_guest::{
    ActionOutcome, HostApi, PluginInfo, QueryInput, ResultItem, SparkGuestPlugin, WasmHost,
};

struct BrowserTabsPlugin;

impl SparkGuestPlugin for BrowserTabsPlugin {
    fn info() -> PluginInfo {
        PluginInfo {
            id: "browser-tabs".into(),
            name: "Browser Tabs".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            description: "Search and switch open tabs across running browsers".into(),
            default_trigger: "tab".into(),
            icon_key: "globe".into(),
            accent_hex: "#3B82F6".into(),
            placeholder: "Search open browser tabs by title or URL".into(),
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
    if host.is_canceled() || !rank::accepted(input.trigger.as_deref(), &input.terms) {
        return Ok(Vec::new());
    }
    let tabs = host.browser_list_tabs()?;
    if host.is_canceled() {
        return Ok(Vec::new());
    }
    let frontmost = host
        .get_context()
        .ok()
        .and_then(|ctx| ctx.frontmost_bundle_id);
    let query = rank::query_text(input.trigger.as_deref(), &input.terms);
    Ok(rank::rank_tabs(
        &tabs,
        &query,
        frontmost.as_deref(),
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
    if action_id != "focus" {
        return Err(format!("unsupported browser tabs action `{action_id}`"));
    }
    let target = rank::decode_focus(payload).ok_or_else(|| "invalid tab target".to_owned())?;
    host.browser_focus_tab(&target.browser, target.window_index, target.tab_index)?;
    Ok(ActionOutcome {
        close_launcher: true,
        toast: Some(format!(
            "Switched to {}",
            rank::browser_label(&target.browser)
        )),
        copy_text: None,
        open_url: None,
        replace_query: None,
        refresh_results: false,
    })
}

spark_plugin_guest::export_spark_plugin!(BrowserTabsPlugin);
