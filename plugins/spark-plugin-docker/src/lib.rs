//! Docker and Podman manager (`dk`).
//!
//! Container and image targets are validated before they reach a CLI argument
//! list. Interactive commands are handed to a terminal as argv, never via a
//! shell string built from untrusted text.

#![allow(clippy::too_many_arguments)]

mod cache;
mod guide;
mod host_exec;
mod items;
mod model;
mod parse;
mod plan;
mod query;
mod terminal;

use spark_plugin_guest::{
    ActionOutcome, HostApi, PluginInfo, QueryInput, ResultItem, SparkGuestPlugin, WasmHost,
};

use plan::run_execute;
use query::run_query;

#[cfg(test)]
mod tests;

const PLUGIN_ID: &str = "docker-manager";
const PLUGIN_NAME: &str = "Docker";
const DESCRIPTION: &str = "Manage containers, images, shell exec, and quick runs";
const TRIGGER: &str = "dk";
const ICON_KEY: &str = "terminal";
const ACCENT_HEX: &str = "#0EA5E9";
const PLACEHOLDER: &str = "Containers, or `img <name>` to search & run images";

struct DockerPlugin;

impl SparkGuestPlugin for DockerPlugin {
    fn info() -> PluginInfo {
        PluginInfo {
            id: PLUGIN_ID.to_owned(),
            name: PLUGIN_NAME.to_owned(),
            version: env!("CARGO_PKG_VERSION").to_owned(),
            description: DESCRIPTION.to_owned(),
            default_trigger: TRIGGER.to_owned(),
            icon_key: ICON_KEY.to_owned(),
            accent_hex: ACCENT_HEX.to_owned(),
            placeholder: PLACEHOLDER.to_owned(),
        }
    }

    fn query(input: QueryInput) -> Result<Vec<ResultItem>, String> {
        query_with(&WasmHost, input)
    }

    fn execute(action_id: String, payload: String) -> Result<ActionOutcome, String> {
        execute_with(&WasmHost, &action_id, &payload)
    }
}

fn query_with(host: &impl HostApi, input: QueryInput) -> Result<Vec<ResultItem>, String> {
    Ok(run_query(host, &input))
}

fn execute_with(
    host: &impl HostApi,
    action_id: &str,
    payload: &str,
) -> Result<ActionOutcome, String> {
    run_execute(host, action_id, payload)
}

spark_plugin_guest::export_spark_plugin!(DockerPlugin);
