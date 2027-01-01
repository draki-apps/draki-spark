use spark_plugin_guest::{
    ActionOutcome, PluginInfo, PreviewDocument, QueryInput, ResultItem, SparkGuestPlugin, WasmHost,
};

use super::items::{execute_with, preview_path, query_with};

struct JwtPlugin;

impl SparkGuestPlugin for JwtPlugin {
    fn info() -> PluginInfo {
        PluginInfo {
            id: "jwt-cert".into(),
            name: "JWT & Certificates".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            description: "Decode JWT tokens and inspect X.509 certificates".into(),
            default_trigger: "jwt".into(),
            icon_key: "key".into(),
            accent_hex: "#8B5CF6".into(),
            placeholder: "Paste a JWT (eyJ...) or select a .pem/.crt/.cer file".into(),
        }
    }

    fn query(input: QueryInput) -> Result<Vec<ResultItem>, String> {
        query_with(&WasmHost, &input)
    }

    fn execute(action_id: String, payload: String) -> Result<ActionOutcome, String> {
        execute_with(&WasmHost, &action_id, &payload)
    }

    fn preview_file(path: String, _page: u32) -> Result<Option<PreviewDocument>, String> {
        preview_path(&WasmHost, &path)
    }
}

spark_plugin_guest::export_spark_plugin!(JwtPlugin);
