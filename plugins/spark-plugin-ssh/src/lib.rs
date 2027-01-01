//! Search `~/.ssh/config` hosts and connect with `ssh <alias>` in a terminal.

#![cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]

mod items;
mod launch;
mod parse;

#[cfg(test)]
mod tests;

use spark_plugin_guest::{
    ActionOutcome, HostApi, PluginInfo, QueryInput, ResultItem, SparkGuestPlugin, WasmHost,
};

use items::{items_for_loaded, query_terms};
use launch::connect;
use parse::{HostFs, parse_ssh_config};

const META_DESCRIPTION: &str = "Search ~/.ssh/config hosts and connect in terminal";
const META_PLACEHOLDER: &str = "Search SSH hosts by alias, IP, or user";

struct SshPlugin;

impl SparkGuestPlugin for SshPlugin {
    fn info() -> PluginInfo {
        PluginInfo {
            id: "ssh-connect".to_owned(),
            name: "SSH Connect".to_owned(),
            version: env!("CARGO_PKG_VERSION").to_owned(),
            description: META_DESCRIPTION.to_owned(),
            default_trigger: "ssh".to_owned(),
            icon_key: "terminal".to_owned(),
            accent_hex: "#14B8A6".to_owned(),
            placeholder: META_PLACEHOLDER.to_owned(),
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
    host: &impl HostApi,
    input: QueryInput,
) -> Result<Vec<ResultItem>, String> {
    if host.is_canceled() {
        return Ok(Vec::new());
    }
    let triggered = input
        .trigger
        .as_deref()
        .is_some_and(|trigger| !trigger.trim().is_empty());
    let raw = if input.terms.trim().is_empty() {
        input.raw_query.trim()
    } else {
        input.terms.trim()
    };
    if !triggered && !items::matches_global_query(raw) {
        return Ok(Vec::new());
    }
    let context = host.get_context()?;
    let home = context.home_dir.unwrap_or_default();
    let config = format!("{home}/.ssh/config");
    let hosts = parse_ssh_config(&HostFs(host), &config, &home);
    if host.is_canceled() {
        return Ok(Vec::new());
    }
    let terms = query_terms(input.trigger.as_deref(), &input.terms, &input.raw_query);
    Ok(items_for_loaded(hosts, &terms, input.limit))
}

pub(crate) fn execute_with(
    host: &impl HostApi,
    action_id: &str,
    payload: &str,
) -> Result<ActionOutcome, String> {
    if host.is_canceled() {
        return Err("cancelled".to_owned());
    }
    if action_id != "connect" {
        return Err(format!("unsupported ssh action `{action_id}`"));
    }
    let alias = payload.trim();
    let context = host.get_context()?;
    let hint = context.frontmost_app.unwrap_or_default();
    connect(host, alias, &context.os, &hint)
}

spark_plugin_guest::export_spark_plugin!(SshPlugin);
