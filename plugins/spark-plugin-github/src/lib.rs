//! Data-only GitHub search plugin. It returns plain result records; the native host draws them.

#![cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]

mod cache;
mod hints;
mod items;
mod plan;
#[cfg(test)]
mod tests;

pub(crate) use spark_plugin_guest::ResultItem;
use spark_plugin_guest::{
    ActionOutcome, HostApi, PluginInfo, QueryInput, SparkGuestPlugin, WasmHost, outcome_refresh,
};

use hints::{quick_items, refresh_item};
use items::{is_safe_http_url, limit_items};
use plan::{Remote, resolve_search};

const USER_AGENT: &str = "draki-spark-github-plugin/0.3";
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
    let trimmed = input.terms.trim();
    if trimmed.eq_ignore_ascii_case("refresh") {
        let mut items = vec![refresh_item("")];
        items.extend(quick_items(""));
        return Ok(limit_items(items, input.limit));
    }
    let quick = quick_items(&input.terms);
    if trimmed.chars().count() < 2 {
        return Ok(limit_items(quick, input.limit));
    }
    match resolve_search(host, &input.terms) {
        Remote::Cancelled => Ok(Vec::new()),
        Remote::Unavailable => Ok(limit_items(quick, input.limit)),
        Remote::Diagnostic(hint) => {
            if host.is_canceled() {
                return Ok(Vec::new());
            }
            let mut out = vec![*hint];
            out.extend(quick);
            Ok(limit_items(out, input.limit))
        }
        Remote::Items {
            mut items,
            from_cache,
        } => {
            if host.is_canceled() {
                return Ok(Vec::new());
            }
            if from_cache {
                items.push(refresh_item(trimmed));
            }
            items.extend(quick);
            if !from_cache {
                items.push(refresh_item(trimmed));
            }
            Ok(limit_items(items, input.limit))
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
    if action_id == "refresh" {
        let _ = cache::clear_cache(host);
        let mut out = outcome_refresh();
        out.toast = Some("Refreshed GitHub search cache".to_string());
        return Ok(out);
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
    if (action_id.starts_with("open") || action_id.starts_with("search"))
        && is_safe_http_url(&payload)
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
    if is_safe_http_url(&payload) {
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
