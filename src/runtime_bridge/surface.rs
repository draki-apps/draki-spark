//! Forwards manifest context rings, view modes, and drawer actions to the hub.

use std::sync::Arc;

use super::SparkRuntime;
use super::browse::expand_browse_path;
use super::runtime::RUNTIME;
use super::types::ActionFuture;
pub use crate::plugin_hub::{DrawerActionSpec, RingTool};

fn installed() -> Option<Arc<SparkRuntime>> {
    RUNTIME.get().cloned()
}

pub fn view_modes_for_trigger(trigger: &str) -> Option<(String, Vec<(String, String)>)> {
    installed()?.hub.view_modes_for_trigger(trigger)
}

pub fn directory_ring_tools(dir: &std::path::Path) -> Vec<RingTool> {
    match installed() {
        Some(runtime) => runtime.hub.directory_ring_tools(dir),
        None => vec![files_tool()],
    }
}

pub fn context_actions_for_item(
    kind: &str,
    path: &str,
    url: Option<&str>,
) -> Vec<DrawerActionSpec> {
    installed()
        .map(|runtime| runtime.hub.context_actions_for_item(kind, path, url))
        .unwrap_or_default()
}

pub fn expand_context_path(raw: &str) -> std::path::PathBuf {
    expand_browse_path(raw)
}

pub fn active_directory_display() -> Option<String> {
    let dir = installed()?.hub.active_dir()?;
    let text = dir.to_string_lossy().into_owned();
    (!text.trim().is_empty()).then_some(text)
}

pub fn set_directory_context(raw: &str) {
    let Some(runtime) = installed() else {
        return;
    };
    runtime
        .hub
        .set_active_context(Some(expand_browse_path(raw)), Vec::new());
}

pub fn clear_directory_context() {
    let Some(runtime) = installed() else {
        return;
    };
    runtime.hub.set_active_context(None, Vec::new());
}

pub fn execute_context_action_async(
    plugin_id: String,
    action_id: String,
    payload: String,
) -> ActionFuture {
    let runtime = super::install();
    Box::pin(async move {
        runtime
            .execute_plugin("", "", &plugin_id, &action_id, &payload)
            .await
    })
}

fn files_tool() -> RingTool {
    RingTool {
        id: "files".to_string(),
        label: "Files".to_string(),
        keyword: String::new(),
        tab_order: 10,
    }
}
