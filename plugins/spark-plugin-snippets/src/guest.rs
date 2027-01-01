use spark_plugin_guest::{
    ActionOutcome, PluginInfo, QueryInput, ResultItem, SparkGuestPlugin, WasmHost,
};

use super::items::{execute_with, query_with};

struct SnippetsPlugin;

impl SparkGuestPlugin for SnippetsPlugin {
    fn info() -> PluginInfo {
        PluginInfo {
            id: "snippets".into(),
            name: "Snippets".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            description: "Expand saved snippets, dates, and tab-stop placeholders".into(),
            default_trigger: "snip".into(),
            icon_key: "snippet".into(),
            accent_hex: "#F97316".into(),
            placeholder: "Search snippets".into(),
        }
    }

    fn query(input: QueryInput) -> Result<Vec<ResultItem>, String> {
        query_with(&WasmHost, &input)
    }

    fn execute(action_id: String, payload: String) -> Result<ActionOutcome, String> {
        execute_with(&WasmHost, &action_id, &payload)
    }
}

spark_plugin_guest::export_spark_plugin!(SnippetsPlugin);
