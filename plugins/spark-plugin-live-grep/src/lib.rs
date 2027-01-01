//! Live Grep: ripgrep in the active directory, with an allowlisted flag set.

mod items;
mod parse;

#[cfg(test)]
mod tests;

use spark_plugin_guest::{
    ActionOutcome, ExecRequest, HostApi, PluginInfo, QueryInput, ResultItem, SparkGuestPlugin,
    WasmHost,
};

use items::{hint_item, match_item, truncate_chars, usage_hint};
use parse::{parse_grep_args, rg_command_args};

const READ_CAP_FLOOR: usize = 20;

struct LiveGrepPlugin;

impl SparkGuestPlugin for LiveGrepPlugin {
    fn info() -> PluginInfo {
        PluginInfo {
            id: "live-grep".to_owned(),
            name: "Live Grep".to_owned(),
            version: env!("CARGO_PKG_VERSION").to_owned(),
            description: "Search file contents in the current directory with ripgrep".to_owned(),
            default_trigger: "rg".to_owned(),
            icon_key: "search".to_owned(),
            accent_hex: "#F97316".to_owned(),
            placeholder: "Search file contents (supports -t rs, -i, ...)".to_owned(),
        }
    }

    fn query(input: QueryInput) -> Result<Vec<ResultItem>, String> {
        query_with(&WasmHost, input)
    }

    fn execute(action_id: String, _payload: String) -> Result<ActionOutcome, String> {
        Err(format!("unsupported live grep action `{action_id}`"))
    }
}

pub fn query_with(host: &impl HostApi, input: QueryInput) -> Result<Vec<ResultItem>, String> {
    if host.is_canceled() {
        return Ok(Vec::new());
    }
    let trigger = input.trigger.as_deref().unwrap_or("").trim();
    if !trigger.eq_ignore_ascii_case("rg") {
        return Ok(Vec::new());
    }
    let text = input.terms.trim();
    if text.is_empty() {
        return Ok(vec![usage_hint()]);
    }
    let query = match parse_grep_args(text) {
        Ok(query) => query,
        Err(reject) => {
            return Ok(vec![hint_item(
                "live-grep:hint:reject",
                &reject.title,
                &reject.subtitle,
            )]);
        }
    };
    let context = match host.get_context() {
        Ok(context) => context,
        Err(err) => {
            return Ok(vec![hint_item(
                "live-grep:hint:context",
                "Could not read the active directory",
                &truncate_chars(&err, 180),
            )]);
        }
    };
    let Some(root) = context
        .active_dir
        .as_deref()
        .map(str::trim)
        .filter(|root| !root.is_empty())
    else {
        return Ok(vec![hint_item(
            "live-grep:hint:root",
            "No active directory",
            "Open a folder, then search its contents",
        )]);
    };
    let args = rg_command_args(&query, root);
    let response = match host.exec_command(&ExecRequest {
        program: "rg".to_owned(),
        args,
        cwd: Some(root.to_owned()),
        env: Vec::new(),
        stdin: None,
        timeout_ms: Some(8_000),
    }) {
        Ok(response) => response,
        Err(err) => {
            let lower = err.to_ascii_lowercase();
            if lower.contains("not found") || lower.contains("no such") {
                return Ok(vec![missing_rg_item()]);
            }
            return Ok(vec![hint_item(
                "live-grep:hint:spawn",
                "Could not run ripgrep",
                &truncate_chars(&err, 180),
            )]);
        }
    };
    if host.is_canceled() {
        return Ok(Vec::new());
    }
    let cap = usize::try_from(input.limit)
        .unwrap_or(READ_CAP_FLOOR)
        .max(READ_CAP_FLOOR);
    let stdout = String::from_utf8_lossy(&response.stdout);
    let root_path = std::path::Path::new(root);
    let mut items = Vec::new();
    for line in stdout.lines() {
        let Some(parsed) = items::parse_vimgrep(line) else {
            continue;
        };
        let index = items.len();
        items.push(match_item(&parsed, root_path, index));
        if items.len() >= cap {
            break;
        }
    }
    if !items.is_empty() {
        return Ok(items);
    }
    if response.exit_code == 0 || response.exit_code == 1 {
        return Ok(vec![hint_item(
            "live-grep:hint:empty",
            "No matches",
            "Nothing in this folder matched",
        )]);
    }
    let detail = String::from_utf8_lossy(&response.stderr);
    let detail = if detail.trim().is_empty() {
        "ripgrep exited with an error".to_owned()
    } else {
        truncate_chars(detail.trim(), 180)
    };
    Ok(vec![hint_item(
        "live-grep:hint:error",
        "ripgrep failed",
        &detail,
    )])
}

fn missing_rg_item() -> ResultItem {
    hint_item(
        "live-grep:hint:missing",
        "ripgrep (rg) is not installed",
        "Install ripgrep to search file contents",
    )
}

spark_plugin_guest::export_spark_plugin!(LiveGrepPlugin);
