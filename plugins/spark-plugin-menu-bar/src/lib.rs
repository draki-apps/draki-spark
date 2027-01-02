//! Search and press menu commands in the frontmost app.

#![cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]

mod menu;
mod score;

#[cfg(test)]
mod tests;

use spark_plugin_guest::{
    ActionOutcome, HostApi, PluginInfo, QueryInput, ResultItem, SparkGuestPlugin, WasmHost,
};

struct MenuBarPlugin;

impl SparkGuestPlugin for MenuBarPlugin {
    fn info() -> PluginInfo {
        PluginInfo {
            id: "menu-bar".into(),
            name: "Menu Bar Search".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            description: "Find and run menu commands in the frontmost app".into(),
            default_trigger: "menu".into(),
            icon_key: "command".into(),
            accent_hex: "#8B5CF6".into(),
            placeholder: "Search frontmost app menu commands...".into(),
        }
    }

    fn query(input: QueryInput) -> Result<Vec<ResultItem>, String> {
        query_with(&WasmHost, input)
    }

    fn execute(action_id: String, payload: String) -> Result<ActionOutcome, String> {
        execute_with(&WasmHost, &action_id, &payload)
    }
}

pub(crate) fn query_with(
    host: &(impl HostApi + ?Sized),
    input: QueryInput,
) -> Result<Vec<ResultItem>, String> {
    if host.is_canceled() || !triggered(input.trigger.as_deref()) {
        return Ok(Vec::new());
    }
    let ctx = host.get_context()?;
    let Some(pid) = ctx.frontmost_pid else {
        return Ok(vec![menu::hint(
            "menu-bar:hint:target",
            "No frontmost app captured",
            "Summon Spark with the hotkey so the previous app can be searched",
        )]);
    };
    let raw = host.ax_collect_menu_json(pid)?;
    if host.is_canceled() {
        return Ok(Vec::new());
    }
    let app = ctx.frontmost_app.unwrap_or_default();
    menu::results(&raw, &input.terms, &app, pid, input.limit)
}

pub(crate) fn execute_with(
    host: &(impl HostApi + ?Sized),
    action_id: &str,
    payload: &str,
) -> Result<ActionOutcome, String> {
    if host.is_canceled() {
        return Err("cancelled".into());
    }
    if action_id != "press" {
        return Err(format!("unsupported menu action `{action_id}`"));
    }
    let (pid, path) = menu::decode(payload).ok_or_else(|| "invalid menu path".to_owned())?;
    host.ax_invoke_menu_json(pid, &path)?;
    Ok(ActionOutcome {
        close_launcher: true,
        toast: Some("Ran menu command".into()),
        copy_text: None,
        open_url: None,
        replace_query: None,
        refresh_results: false,
    })
}

fn triggered(trigger: Option<&str>) -> bool {
    trigger
        .map(str::trim)
        .is_some_and(|trigger| trigger.eq_ignore_ascii_case("menu"))
}

spark_plugin_guest::export_spark_plugin!(MenuBarPlugin);
