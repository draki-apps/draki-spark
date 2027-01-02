//! Tailscale peer search via `tailscale status --json` with short-TTL KV caching.

mod cache;
mod items;
mod parse;

#[cfg(test)]
mod tests;

use spark_plugin_guest::{
    ActionOutcome, ExecRequest, ExecResponse, HostApi, PluginInfo, QueryInput, ResultItem,
    SparkGuestPlugin, WasmHost,
};

use cache::{invalidate_cache, read_cached_peers, write_cached_peers};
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

    fn execute(action_id: String, payload: String) -> Result<ActionOutcome, String> {
        execute_with(&WasmHost, &action_id, &payload)
    }
}

pub fn execute_with(
    host: &impl HostApi,
    action_id: &str,
    _payload: &str,
) -> Result<ActionOutcome, String> {
    if host.is_canceled() {
        return Err("cancelled".to_owned());
    }
    if action_id == "refresh" {
        invalidate_cache(host);
        return Ok(ActionOutcome {
            close_launcher: false,
            toast: Some("Refreshed Tailscale peers".to_owned()),
            copy_text: None,
            open_url: None,
            replace_query: None,
            refresh_results: true,
        });
    }
    Err(format!("unsupported tailscale action `{action_id}`"))
}

pub fn query_with(host: &impl HostApi, input: QueryInput) -> Result<Vec<ResultItem>, String> {
    if host.is_canceled() {
        return Ok(Vec::new());
    }
    let limit = if input.limit == 0 {
        50
    } else {
        input.limit as usize
    };
    let query = search_text(&input);

    if let Some(cached) = read_cached_peers(host) {
        return Ok(items_from_peers(&cached, query, limit));
    }

    let response = match run_tailscale_status(host) {
        Ok(response) => response,
        Err(err) => {
            if host.is_canceled() {
                return Ok(Vec::new());
            }
            let lower = err.to_ascii_lowercase();
            if lower.contains("cancelled") || lower.contains("canceled") {
                return Ok(Vec::new());
            }
            if lower.contains("not found")
                || lower.contains("no such")
                || lower.contains("enoent")
                || lower.contains("cannot find")
            {
                return Ok(vec![hint_item(
                    "Tailscale CLI not found — install Tailscale and sign in",
                    "Install Tailscale from tailscale.com/download, then run `tailscale up`.",
                )]);
            }
            return Ok(vec![hint_item(
                "Tailscale could not be queried — check that tailscaled is running",
                &truncate_chars(err.trim(), 160),
            )]);
        }
    };
    if host.is_canceled() {
        return Ok(Vec::new());
    }
    if response.exit_code != 0 {
        let stderr = String::from_utf8_lossy(&response.stderr);
        let detail = stderr.trim();
        let subtitle = if detail.is_empty() {
            "Open the Tailscale app or start `tailscaled`, then run `tailscale up`.".to_owned()
        } else {
            truncate_chars(detail, 160)
        };
        return Ok(vec![hint_item(
            "Tailscale is not running — open Tailscale or run tailscale up",
            &subtitle,
        )]);
    }
    let stdout = String::from_utf8_lossy(&response.stdout);
    match parse_tailscale_status(&stdout) {
        TailscaleSnapshot::Hint { title, subtitle } => Ok(vec![hint_item(&title, &subtitle)]),
        TailscaleSnapshot::Ready(peers) => {
            write_cached_peers(host, &peers);
            Ok(items_from_peers(&peers, query, limit))
        }
    }
}

fn run_tailscale_status(host: &impl HostApi) -> Result<ExecResponse, String> {
    let args = vec!["status".to_owned(), "--json".to_owned()];
    validate_exec("tailscale", &args)?;
    host.exec_command(&ExecRequest {
        program: "tailscale".to_owned(),
        args,
        cwd: None,
        env: Vec::new(),
        stdin: None,
        timeout_ms: Some(5_000),
    })
}

pub(crate) fn validate_exec(program: &str, args: &[String]) -> Result<(), String> {
    if program != "tailscale" {
        return Err(format!("refusing non-allowlisted command `{program}`"));
    }
    for arg in args {
        if arg.is_empty()
            || arg
                .chars()
                .any(|ch| ch.is_control() || matches!(ch, '\u{2028}' | '\u{2029}'))
        {
            return Err("refusing unsafe tailscale argument".to_owned());
        }
    }
    Ok(())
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

pub(crate) fn truncate_chars(text: &str, max_chars: usize) -> String {
    if max_chars == 0 {
        return String::new();
    }
    let count = text.chars().count();
    if count <= max_chars {
        return text.to_owned();
    }
    let mut shortened: String = text.chars().take(max_chars.saturating_sub(1)).collect();
    shortened.push('…');
    shortened
}

spark_plugin_guest::export_spark_plugin!(TailscalePlugin);
