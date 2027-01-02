//! Data-only GitHub search plugin. It returns plain result records; the native host draws them.

#![allow(clippy::too_many_arguments)]

mod items;
mod plan;
#[cfg(test)]
mod tests;

pub(crate) use spark_plugin_guest::ResultItem;
use spark_plugin_guest::{
    ActionOutcome, HostApi, PluginInfo, QueryInput, SparkGuestPlugin, WasmHost,
};

use items::{limit_items, quick_items};
use plan::{Remote, fetch_remote};

const USER_AGENT: &str = "draki-spark-github-plugin/0.1";
const MAX_RESULTS: usize = 6;

struct GithubPlugin;

impl SparkGuestPlugin for GithubPlugin {
    fn info() -> PluginInfo {
        PluginInfo {
            id: "github".to_string(),
            name: "GitHub".to_string(),
            version: env!("CARGO_PKG_VERSION").to_string(),
            description: "Search GitHub repositories, issues, and pull requests".to_string(),
            default_trigger: "gh".to_string(),
            icon_key: "github".to_string(),
            accent_hex: "#24292F".to_string(),
            placeholder: "Search GitHub repos or type issue:<query>...".to_string(),
        }
    }

    fn query(input: QueryInput) -> Result<Vec<ResultItem>, String> {
        query_with(&WasmHost, input)
    }

    fn execute(action_id: String, payload: String) -> Result<ActionOutcome, String> {
        execute_with(&WasmHost, action_id, payload)
    }
}

pub(crate) fn query_with(
    host: &impl HostApi,
    input: QueryInput,
) -> Result<Vec<ResultItem>, String> {
    if host.is_canceled() {
        return Ok(Vec::new());
    }
    let quick = quick_items(&input.terms);
    if input.terms.len() < 2 {
        return Ok(limit_items(quick, input.limit));
    }
    match fetch_remote(host, &input.terms) {
        Remote::Cancelled => Ok(Vec::new()),
        Remote::Unavailable => Ok(limit_items(quick, input.limit)),
        Remote::AuthNotice(notice) => {
            if host.is_canceled() {
                return Ok(Vec::new());
            }
            let mut combined = vec![*notice];
            combined.extend(quick);
            Ok(limit_items(combined, input.limit))
        }
        Remote::Items(mut remote) => {
            if host.is_canceled() {
                return Ok(Vec::new());
            }
            remote.extend(quick);
            Ok(limit_items(remote, input.limit))
        }
    }
}

pub(crate) fn execute_with(
    host: &impl HostApi,
    action_id: String,
    payload: String,
) -> Result<ActionOutcome, String> {
    if host.is_canceled() {
        return Err("canceled".to_string());
    }
    if action_id.starts_with("copy") {
        return Ok(ActionOutcome {
            close_launcher: false,
            toast: Some("Copied".to_string()),
            copy_text: Some(payload),
            open_url: None,
            replace_query: None,
            refresh_results: false,
        });
    }
    if action_id.starts_with("open")
        || payload.starts_with("https://")
        || payload.starts_with("http://")
    {
        return Ok(ActionOutcome {
            close_launcher: true,
            toast: None,
            copy_text: None,
            open_url: Some(payload),
            replace_query: None,
            refresh_results: false,
        });
    }
    Ok(ActionOutcome {
        close_launcher: false,
        toast: Some(format!("Unknown GitHub action `{action_id}`")),
        copy_text: None,
        open_url: None,
        replace_query: None,
        refresh_results: false,
    })
}

spark_plugin_guest::export_spark_plugin!(GithubPlugin);
