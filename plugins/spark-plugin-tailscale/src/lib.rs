//! Tailscale peer search via `tailscale status --json`.

mod items;
mod parse;

#[cfg(test)]
mod tests;

use spark_plugin_guest::{
    ActionOutcome, ExecRequest, HostApi, PluginInfo, QueryInput, ResultItem, SparkGuestPlugin,
    WasmHost,
};

use items::{hint_item, items_from_peers};
use parse::{TailscaleSnapshot, parse_tailscale_status};

struct TailscalePlugin;

impl SparkGuestPlugin for TailscalePlugin {
    fn info() -> PluginInfo {
        PluginInfo {
            id: "tailscale".to_owned(),
            name: "Tailscale".to_owned(),
            version: env!("CARGO_PKG_VERSION").to_owned(),
            description: "Search Tailscale peers and copy tailnet addresses".to_owned(),
            default_trigger: "ts".to_owned(),
            icon_key: "network".to_owned(),
            accent_hex: "#4C7BF4".to_owned(),
            placeholder: "Search tailnet peers".to_owned(),
        }
    }

    fn query(input: QueryInput) -> Result<Vec<ResultItem>, String> {
        query_with(&WasmHost, input)
    }

    fn execute(action_id: String, _payload: String) -> Result<ActionOutcome, String> {
        Err(format!("unsupported tailscale action `{action_id}`"))
    }
}

pub fn query_with(host: &impl HostApi, input: QueryInput) -> Result<Vec<ResultItem>, String> {
    if host.is_canceled() {
        return Ok(Vec::new());
    }
    let response = match host.exec_command(&ExecRequest {
        program: "tailscale".to_owned(),
        args: vec!["status".to_owned(), "--json".to_owned()],
        cwd: None,
        env: Vec::new(),
        stdin: None,
        timeout_ms: Some(5_000),
    }) {
        Ok(response) => response,
        Err(err) => {
            let lower = err.to_ascii_lowercase();
            if lower.contains("not found") || lower.contains("no such") {
                return Ok(vec![hint_item(
                    "Tailscale CLI not found — install Tailscale and sign in",
                    "Install Tailscale, then run tailscale up",
                )]);
            }
            return Ok(Vec::new());
        }
    };
    if host.is_canceled() {
        return Ok(Vec::new());
    }
    if response.exit_code != 0 {
        let detail = String::from_utf8_lossy(&response.stderr);
        let detail = truncate_chars(detail.trim(), 160);
        return Ok(vec![hint_item(
            "Tailscale is not running — open Tailscale or run tailscale up",
            &detail,
        )]);
    }
    let stdout = String::from_utf8_lossy(&response.stdout);
    match parse_tailscale_status(&stdout) {
        TailscaleSnapshot::Hint { title, subtitle } => Ok(vec![hint_item(&title, &subtitle)]),
        TailscaleSnapshot::Ready(peers) => {
            let limit = if input.limit == 0 {
                50
            } else {
                input.limit as usize
            };
            Ok(items_from_peers(&peers, search_text(&input), limit))
        }
    }
}

fn search_text(input: &QueryInput) -> &str {
    if input
        .trigger
        .as_deref()
        .is_some_and(|trigger| !trigger.trim().is_empty())
    {
        input.terms.trim()
    } else {
        let terms = input.terms.trim();
        if terms.is_empty() {
            input.raw_query.trim()
        } else {
            terms
        }
    }
}

fn truncate_chars(text: &str, max_chars: usize) -> String {
    let count = text.chars().count();
    if count <= max_chars {
        return text.to_owned();
    }
    let mut shortened: String = text.chars().take(max_chars.saturating_sub(1)).collect();
    shortened.push('…');
    shortened
}

spark_plugin_guest::export_spark_plugin!(TailscalePlugin);
