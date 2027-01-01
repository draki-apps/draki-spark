use spark_plugin_guest::{PluginInfo, QueryInput, ResultItem, SparkGuestPlugin, WasmHost};

use super::items::query_with;

struct QuicklinksPlugin;

impl SparkGuestPlugin for QuicklinksPlugin {
    fn info() -> PluginInfo {
        PluginInfo {
            id: "quicklinks".into(),
            name: "Quicklinks".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            description: "Open saved links, search templates, and local paths".into(),
            default_trigger: "ql".into(),
            icon_key: "globe".into(),
            accent_hex: "#006CEC".into(),
            placeholder: "Search quicklinks or type <keyword> <query>".into(),
        }
    }

    fn query(input: QueryInput) -> Result<Vec<ResultItem>, String> {
        query_with(&WasmHost, &input)
    }

    fn execute(
        action_id: String,
        _payload: String,
    ) -> Result<spark_plugin_guest::ActionOutcome, String> {
        Err(format!("unsupported quicklinks action `{action_id}`"))
    }
}

spark_plugin_guest::export_spark_plugin!(QuicklinksPlugin);
