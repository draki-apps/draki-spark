//! Read-only history search across Chromium, Safari, and Firefox snapshots.

#![cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]

mod load;
mod rank;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_rank;

use spark_plugin_guest::{
    ActionOutcome, HostApi, PluginInfo, QueryInput, ResultItem, SparkGuestPlugin, WasmHost,
};

struct HistoryPlugin;

impl SparkGuestPlugin for HistoryPlugin {
    fn info() -> PluginInfo {
        PluginInfo {
            id: "browser-history".into(),
            name: "Browser History".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            description:
                "Search Chrome, Chromium, Arc, Brave, Edge, Vivaldi, Safari, and Firefox history"
                    .into(),
            default_trigger: "hist".into(),
            icon_key: "globe".into(),
            accent_hex: "#64D2FF".into(),
            placeholder: "Search browser history".into(),
        }
    }

    fn query(input: QueryInput) -> Result<Vec<ResultItem>, String> {
        query_with(&WasmHost, input)
    }

    fn execute(action_id: String, _payload: String) -> Result<ActionOutcome, String> {
        Err(format!("unsupported history action `{action_id}`"))
    }
}

pub(crate) fn query_with(
    host: &(impl HostApi + ?Sized),
    input: QueryInput,
) -> Result<Vec<ResultItem>, String> {
    let trigger = input.trigger.as_deref().unwrap_or("").trim();
    if host.is_canceled() || !trigger.eq_ignore_ascii_case("hist") {
        return Ok(Vec::new());
    }
    let entries = load::collect(host)?;
    if host.is_canceled() {
        return Ok(Vec::new());
    }
    Ok(rank::items(&entries, &input.terms, input.limit))
}

spark_plugin_guest::export_spark_plugin!(HistoryPlugin);
