use spark_plugin_guest::{
    ActionOutcome, PluginInfo, QueryInput, ResultItem, SparkGuestPlugin, WasmHost,
};

use super::items::{execute_with, query_with};

struct HashPlugin;

impl SparkGuestPlugin for HashPlugin {
    fn info() -> PluginInfo {
        PluginInfo {
            id: "hash-tools".into(),
            name: "Hash & Base64".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            description: "Stream file hashes, verify checksums, and encode Base64".into(),
            default_trigger: "hash".into(),
            icon_key: "hash".into(),
            accent_hex: "#8B5CF6".into(),
            placeholder: "Text, file path, checksum, or Base64".into(),
        }
    }

    fn query(input: QueryInput) -> Result<Vec<ResultItem>, String> {
        query_with(&WasmHost, &input)
    }

    fn execute(action_id: String, payload: String) -> Result<ActionOutcome, String> {
        execute_with(&WasmHost, &action_id, &payload)
    }
}

spark_plugin_guest::export_spark_plugin!(HashPlugin);
