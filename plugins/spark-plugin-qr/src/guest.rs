use spark_plugin_guest::{
    ActionOutcome, PluginInfo, QueryInput, ResultItem, SparkGuestPlugin, WasmHost,
};

use super::items::{execute_with, query_with};

struct QrPlugin;

impl SparkGuestPlugin for QrPlugin {
    fn info() -> PluginInfo {
        PluginInfo {
            id: "qr-code".into(),
            name: "QR Code".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            description: "Generate scannable QR codes from active browser URL or text".into(),
            default_trigger: "qr".into(),
            icon_key: "qrcode".into(),
            accent_hex: "#10B981".into(),
            placeholder: "Enter URL or text (empty uses active browser tab URL)".into(),
        }
    }

    fn query(input: QueryInput) -> Result<Vec<ResultItem>, String> {
        query_with(&WasmHost, &input)
    }

    fn execute(action_id: String, payload: String) -> Result<ActionOutcome, String> {
        execute_with(&WasmHost, &action_id, &payload)
    }
}

spark_plugin_guest::export_spark_plugin!(QrPlugin);
