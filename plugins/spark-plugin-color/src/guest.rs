use spark_plugin_guest::{
    ActionOutcome, PluginInfo, QueryInput, ResultItem, SparkGuestPlugin, WasmHost,
};

use super::items::{execute_with, query_with};

struct ColorPlugin;

impl SparkGuestPlugin for ColorPlugin {
    fn info() -> PluginInfo {
        PluginInfo {
            id: "color-picker".into(),
            name: "Color Picker".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            description: "Convert and preview HEX, RGB, HSL, and OKLCH colors".into(),
            default_trigger: "color".into(),
            icon_key: "palette".into(),
            accent_hex: "#EC4899".into(),
            placeholder: "Enter #hex, 0xhex, white/gray, rgb(...), hsl(...), or oklch(...)".into(),
        }
    }

    fn query(input: QueryInput) -> Result<Vec<ResultItem>, String> {
        query_with(&WasmHost, &input)
    }

    fn execute(action_id: String, payload: String) -> Result<ActionOutcome, String> {
        execute_with(&WasmHost, &action_id, &payload)
    }
}

spark_plugin_guest::export_spark_plugin!(ColorPlugin);
