use spark_plugin_guest::{
    ActionOutcome, PluginInfo, PreviewDocument, QueryInput, ResultItem, SparkGuestPlugin, WasmHost,
};

use super::query::{execute_with, preview_manifest, query_with};

struct RegistryPlugin;

impl SparkGuestPlugin for RegistryPlugin {
    fn info() -> PluginInfo {
        PluginInfo {
            id: "pkg-registry".into(),
            name: "Package Registry".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            description: "Search crates.io and npm, then audit or update manifests".into(),
            default_trigger: "crate".into(),
            icon_key: "package".into(),
            accent_hex: "#F59E0B".into(),
            placeholder: "Search crates.io or npm, or audit the open manifest".into(),
        }
    }

    fn query(input: QueryInput) -> Result<Vec<ResultItem>, String> {
        query_with(&WasmHost, &input)
    }

    fn execute(action_id: String, payload: String) -> Result<ActionOutcome, String> {
        execute_with(&WasmHost, &action_id, &payload)
    }

    fn preview_file(path: String, _page: u32) -> Result<Option<PreviewDocument>, String> {
        preview_manifest(&WasmHost, &path)
    }
}

spark_plugin_guest::export_spark_plugin!(RegistryPlugin);
