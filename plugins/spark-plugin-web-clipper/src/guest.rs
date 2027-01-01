use spark_plugin_guest::{
    ActionOutcome, PluginInfo, QueryInput, ResultItem, SparkGuestPlugin, WasmHost,
};

use super::items::{execute_with, query_with};

struct ClipPlugin;

impl SparkGuestPlugin for ClipPlugin {
    fn info() -> PluginInfo {
        PluginInfo {
            id: "web-clipper".into(),
            name: "Web Clipper".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            description: "Strip tracking params and clip active browser tabs as Markdown".into(),
            default_trigger: "clip".into(),
            icon_key: "globe".into(),
            accent_hex: "#10B981".into(),
            placeholder: "Clean URL or clip active tab as Markdown".into(),
        }
    }

    fn query(input: QueryInput) -> Result<Vec<ResultItem>, String> {
        query_with(&WasmHost, &input)
    }

    fn execute(action_id: String, payload: String) -> Result<ActionOutcome, String> {
        execute_with(&WasmHost, &action_id, &payload)
    }
}

spark_plugin_guest::export_spark_plugin!(ClipPlugin);
