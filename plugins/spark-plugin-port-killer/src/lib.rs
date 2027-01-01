//! Inspect listening ports and terminate the owning process.

mod discover;
mod exec;
mod items;
mod model;
mod parse;
mod query;

#[cfg(test)]
mod tests;

use spark_plugin_guest::{
    ActionOutcome, HostApi, PluginInfo, QueryInput, ResultItem, SparkGuestPlugin, WasmHost,
};

struct PortKillerPlugin;

impl SparkGuestPlugin for PortKillerPlugin {
    fn info() -> PluginInfo {
        PluginInfo {
            id: "port-killer".to_owned(),
            name: "Port Killer".to_owned(),
            version: env!("CARGO_PKG_VERSION").to_owned(),
            description: "Inspect listening network ports and terminate processes".to_owned(),
            default_trigger: "port".to_owned(),
            icon_key: "network".to_owned(),
            accent_hex: "#EF4444".to_owned(),
            placeholder: "Filter by port number (e.g. 3000) or process name".to_owned(),
        }
    }

    fn query(input: QueryInput) -> Result<Vec<ResultItem>, String> {
        query_with(&WasmHost, input)
    }

    fn execute(action_id: String, payload: String) -> Result<ActionOutcome, String> {
        execute_with(&WasmHost, action_id, payload)
    }
}

pub fn query_with(host: &impl HostApi, input: QueryInput) -> Result<Vec<ResultItem>, String> {
    query::query_with(host, input)
}

pub fn execute_with(
    host: &impl HostApi,
    action_id: String,
    payload: String,
) -> Result<ActionOutcome, String> {
    exec::execute_with(host, &action_id, &payload)
}

spark_plugin_guest::export_spark_plugin!(PortKillerPlugin);
