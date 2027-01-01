//! tmux integration for Spark.
//!
//! * `resolve_context`: when a terminal's process subtree contains a tmux client, the focused
//!   (or most recently active) client's pane directory becomes Spark's active directory.
//!   Terminals without tmux return `Ok(None)` so Spark's built-in terminal provider handles them.
//! * `tmux` trigger: lists every pane so its directory can be browsed, opened, or switched to.

mod clients;
mod exec;
mod panes;
mod process;
mod resolve;

#[cfg(test)]
mod tests;

use spark_plugin_guest::{
    ActionOutcome, FrontmostApp, HostApi, PluginInfo, ProvidedContext, QueryInput, ResultItem,
    SparkGuestPlugin, WasmHost,
};

struct TmuxPlugin;

impl SparkGuestPlugin for TmuxPlugin {
    fn info() -> PluginInfo {
        PluginInfo {
            id: "tmux".to_owned(),
            name: "tmux".to_owned(),
            version: env!("CARGO_PKG_VERSION").to_owned(),
            description: "Use the focused tmux pane's directory as terminal context and jump to any tmux pane".to_owned(),
            default_trigger: "tmux".to_owned(),
            icon_key: "terminal".to_owned(),
            accent_hex: "#1BB91F".to_owned(),
            placeholder: "Filter tmux panes by session, window, command, or path".to_owned(),
        }
    }

    fn query(input: QueryInput) -> Result<Vec<ResultItem>, String> {
        query_with(&WasmHost, input)
    }

    fn execute(action_id: String, payload: String) -> Result<ActionOutcome, String> {
        execute_with(&WasmHost, &action_id, &payload)
    }

    fn resolve_context(app: FrontmostApp) -> Result<Option<ProvidedContext>, String> {
        resolve_context_with(&WasmHost, &app)
    }
}

pub fn query_with(host: &impl HostApi, input: QueryInput) -> Result<Vec<ResultItem>, String> {
    panes::query_with(host, &input)
}

pub fn execute_with(
    host: &impl HostApi,
    action_id: &str,
    payload: &str,
) -> Result<ActionOutcome, String> {
    panes::execute_with(host, action_id, payload)
}

pub fn resolve_context_with(
    host: &impl HostApi,
    app: &FrontmostApp,
) -> Result<Option<ProvidedContext>, String> {
    resolve::resolve_with(host, app)
}

spark_plugin_guest::export_spark_plugin!(TmuxPlugin);
