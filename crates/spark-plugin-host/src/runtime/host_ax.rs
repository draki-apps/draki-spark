use spark_cap_ax::{
    WindowPreset, collect_app_menu_bar_async, focus_window_async, invoke_menu_path_async,
    list_windows_async, menu_path_from_json,
};
use spark_plugin_sdk::macos_ax::UiNode;

use super::StoreState;
use super::draki::spark_plugin::types::WindowInfo as WitWindow;

impl StoreState {
    pub(super) async fn list_windows(&mut self) -> Result<Vec<WitWindow>, String> {
        self.require_cap("ax:read")?;
        let windows = list_windows_async()
            .await
            .map_err(|err| format!("{err:?}"))?;
        Ok(windows
            .into_iter()
            .map(|window| WitWindow {
                pid: u32::try_from(window.pid).unwrap_or(0),
                window_id: window.window_id,
                app_name: window.app_name,
                bundle_id: window.bundle_id,
                title: window.title,
                minimized: window.minimized,
            })
            .collect())
    }

    pub(super) async fn focus_window(
        &mut self,
        pid: u32,
        title: &str,
        window_id: u32,
    ) -> Result<(), String> {
        self.require_cap("ax:control")?;
        let pid = i32::try_from(pid).map_err(|_| "invalid pid".to_string())?;
        focus_window_async(pid, title.to_string(), window_id)
            .await
            .map(|_| ())
            .map_err(|err| format!("{err:?}"))
    }

    pub(super) async fn apply_preset(&mut self, pid: u32, preset: &str) -> Result<(), String> {
        self.require_cap("ax:control")?;
        let pid = i32::try_from(pid).map_err(|_| "invalid pid".to_string())?;
        let preset =
            WindowPreset::from_id(preset).ok_or_else(|| format!("unknown preset `{preset}`"))?;
        spark_cap_ax::apply_window_preset_async(pid, preset)
            .await
            .map(|_| ())
            .map_err(|err| format!("{err:?}"))
    }

    pub(super) async fn collect_menu(&mut self, pid: u32) -> Result<String, String> {
        self.require_cap("ax:read")?;
        let pid = i32::try_from(pid).map_err(|_| "invalid pid".to_string())?;
        let collected = collect_app_menu_bar_async(pid)
            .await
            .map_err(|err| format!("{err:?}"))?;
        serde_json::to_string(&serde_json::json!({
            "timed_out": collected.timed_out,
            "hit_node_limit": collected.hit_node_limit,
            "root": ui_node_json(&collected.root),
        }))
        .map_err(|err| err.to_string())
    }

    pub(super) async fn invoke_menu(&mut self, pid: u32, path_json: &str) -> Result<(), String> {
        self.require_cap("ax:control")?;
        let pid = i32::try_from(pid).map_err(|_| "invalid pid".to_string())?;
        let path = menu_path_from_json(path_json).map_err(|err| format!("{err:?}"))?;
        invoke_menu_path_async(pid, path)
            .await
            .map(|_| ())
            .map_err(|err| format!("{err:?}"))
    }
}

fn ui_node_json(node: &UiNode) -> serde_json::Value {
    serde_json::json!({
        "role": node.role,
        "title": node.title,
        "enabled": node.enabled,
        "separator": node.separator,
        "cmd_char": node.cmd_char,
        "cmd_modifiers": node.cmd_modifiers,
        "cmd_glyph": node.cmd_glyph,
        "cmd_virtual_key": node.cmd_virtual_key,
        "children": node.children.iter().map(ui_node_json).collect::<Vec<_>>(),
    })
}
