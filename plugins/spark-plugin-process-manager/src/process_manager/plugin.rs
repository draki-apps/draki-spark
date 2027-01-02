//! Guest entry for the process manager.

use spark_plugin_guest::{
    ActionOutcome, HostApi, PluginInfo, QueryInput, ResultItem, SparkGuestPlugin, WasmHost,
};

use super::executil::{self, command_error};
use super::items::{guide_item, items_from_processes};
use super::model::{HostOs, effective_limit, host_os_from};
use super::parse::parse_process_listing;
use super::query::{matches_global_query, query_from_input, search_text};
use super::signal::{parse_pid, pid_is_protected, plan_signal};
use super::stats::collect_host_stats;

pub struct ProcessManagerPlugin;

impl SparkGuestPlugin for ProcessManagerPlugin {
    fn info() -> PluginInfo {
        PluginInfo {
            id: "process-manager".to_owned(),
            name: "Process Manager".to_owned(),
            version: env!("CARGO_PKG_VERSION").to_owned(),
            description: "Monitor CPU, memory, and manage running processes".to_owned(),
            default_trigger: "top".to_owned(),
            icon_key: "process".to_owned(),
            accent_hex: "#FF453A".to_owned(),
            placeholder: "Filter processes, or type `cpu` / `mem`".to_owned(),
        }
    }

    fn query(input: QueryInput) -> Result<Vec<ResultItem>, String> {
        query_with(&WasmHost, input)
    }

    fn execute(action_id: String, payload: String) -> Result<ActionOutcome, String> {
        execute_with(&WasmHost, &action_id, &payload)
    }
}

pub fn query_with(host: &impl HostApi, input: QueryInput) -> Result<Vec<ResultItem>, String> {
    if host.is_canceled() {
        return Ok(Vec::new());
    }
    let triggered = input
        .trigger
        .as_deref()
        .is_some_and(|trigger| !trigger.trim().is_empty());
    if !triggered && !matches_global_query(search_text(&input)) {
        return Ok(Vec::new());
    }
    let os = detect_os(host);
    let parsed = query_from_input(&input);
    let (program, args) = executil::listing_argv(os);
    let listing = match executil::run(host, program, args) {
        Ok(output) => output,
        Err(_) => return Ok(Vec::new()),
    };
    if host.is_canceled() {
        return Ok(Vec::new());
    }
    if listing.exit_code != 0 {
        return Ok(vec![guide_item(
            "Unable to list processes",
            &listing.stderr,
        )]);
    }
    let rows = parse_process_listing(&listing.stdout, matches!(os, HostOs::Windows));
    let stats = collect_host_stats(host, os);
    if host.is_canceled() {
        return Ok(Vec::new());
    }
    Ok(items_from_processes(
        &rows,
        &parsed,
        &stats,
        os,
        host,
        effective_limit(input.limit),
    ))
}

pub fn execute_with(
    host: &impl HostApi,
    action_id: &str,
    payload: &str,
) -> Result<ActionOutcome, String> {
    if host.is_canceled() {
        return Err("canceled".to_owned());
    }
    if let Some(next_query) = sort_query_for_action(action_id) {
        return Ok(ActionOutcome {
            close_launcher: false,
            toast: None,
            copy_text: None,
            open_url: None,
            replace_query: Some(next_query.to_owned()),
            refresh_results: false,
        });
    }
    let os = detect_os(host);
    let pid = parse_pid(payload)?;
    if pid_is_protected(pid) {
        return Err(format!("refusing to signal pid {pid}"));
    }
    let (signal, toast) = plan_signal(os, action_id, pid)?;
    let (program, args) = executil::signal_argv(os, pid, signal);
    let output = executil::run(host, program, args)?;
    if host.is_canceled() {
        return Err("canceled".to_owned());
    }
    if output.exit_code != 0 {
        return Err(command_error(program, &output));
    }
    Ok(ActionOutcome {
        close_launcher: false,
        toast: Some(toast),
        copy_text: None,
        open_url: None,
        replace_query: None,
        refresh_results: true,
    })
}

fn sort_query_for_action(action_id: &str) -> Option<&'static str> {
    match action_id {
        "sort-cpu" => Some("top cpu "),
        "sort-mem" | "sort-memory" => Some("top mem "),
        "sort-pid" => Some("top pid "),
        _ => None,
    }
}

fn detect_os(host: &impl HostApi) -> HostOs {
    host.get_context()
        .map(|context| host_os_from(&context.os))
        .unwrap_or(HostOs::Linux)
}
