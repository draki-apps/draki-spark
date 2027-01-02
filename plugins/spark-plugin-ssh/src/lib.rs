//! Search `~/.ssh/config` hosts and connect with `ssh <alias>` in a terminal.

#![cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]

mod items;
mod launch;
mod parse;

#[cfg(test)]
mod tests;

use spark_plugin_guest::{
    ActionOutcome, ActiveContext, HostApi, PluginInfo, QueryInput, ResultItem, SparkGuestPlugin,
    WasmHost,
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
    let trigger = input.trigger.as_deref().map(str::trim).unwrap_or("");
    let triggered = trigger.eq_ignore_ascii_case("ssh");
    if !trigger.is_empty() && !triggered {
        return Ok(Vec::new());
    }
    let raw = if input.terms.trim().is_empty() {
        input.raw_query.trim()
    } else {
        input.terms.trim()
    };
    if !triggered && !items::matches_global_query(raw) {
        return Ok(Vec::new());
    }
    let context = host.get_context()?;
    let raw_home = context.home_dir.unwrap_or_default();
    let home = raw_home.trim().trim_end_matches(['/', '\\']);
    let terms = query_terms(input.trigger.as_deref(), &input.terms, &input.raw_query);
    if home.is_empty() {
        return Ok(items_for_loaded(Vec::new(), &terms, input.limit));
    }
    let config = format!("{home}/.ssh/config");
    let hosts = parse_ssh_config(&HostFs(host), &config, home);
    if host.is_canceled() {
        return Ok(Vec::new());
    }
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
    let hint = terminal_hint_from_context(&context);
    connect(host, alias, &context.os, &hint)
}

fn terminal_hint_from_context(context: &ActiveContext) -> String {
    match (
        context.frontmost_app.as_deref().map(str::trim),
        context.frontmost_bundle_id.as_deref().map(str::trim),
    ) {
        (Some(app), Some(bundle)) if !app.is_empty() && !bundle.is_empty() => {
            format!("{app} {bundle}")
        }
        (Some(app), _) if !app.is_empty() => app.to_owned(),
        (_, Some(bundle)) if !bundle.is_empty() => bundle.to_owned(),
        _ => String::new(),
    }
}

spark_plugin_guest::export_spark_plugin!(SshPlugin);
