//! Kubernetes context switching, namespaces, pod exec, and port-forward.
//!
//! Data-only guest plugin. The native host draws the rows and runs allowlisted commands.

mod actions;
mod cache;
mod execute;
mod items;
mod model;
mod parse;
mod query;
mod snapshot;

#[cfg(test)]
mod tests;

use spark_plugin_guest::{
    ActionOutcome, PluginInfo, QueryInput, ResultItem, SparkGuestPlugin, WasmHost,
};

struct K8sPlugin;

impl SparkGuestPlugin for K8sPlugin {
    fn info() -> PluginInfo {
        PluginInfo {
            id: "k8s-manager".to_owned(),
            name: "Kubernetes".to_owned(),
            version: env!("CARGO_PKG_VERSION").to_owned(),
            description: "Switch contexts & namespaces, exec into pods, and port-forward"
                .to_owned(),
            default_trigger: "k8s".to_owned(),
            icon_key: "terminal".to_owned(),
            accent_hex: "#326CE5".to_owned(),
            placeholder: "Pods, `ctx` contexts, `ns` namespaces, or `pf` port-forward".to_owned(),
        }
    }

    fn query(input: QueryInput) -> Result<Vec<ResultItem>, String> {
        query::run_query(&WasmHost, input)
    }

    fn execute(action_id: String, payload: String) -> Result<ActionOutcome, String> {
        execute::run_execute(&WasmHost, &action_id, &payload)
    }
}

spark_plugin_guest::export_spark_plugin!(K8sPlugin);
