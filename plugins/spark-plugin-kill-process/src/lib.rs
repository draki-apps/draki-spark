//! Find running processes and terminate them safely without a shell.

mod items;
mod rows;

#[cfg(test)]
mod tests;

use spark_plugin_guest::{
    ActionOutcome, ExecRequest, ExecResponse, HostApi, PluginInfo, QueryInput, ResultItem,
    SparkGuestPlugin, WasmHost,
};

use items::{guide_item, items_from_processes_for_os, truncate_chars};
use rows::{parse_listing, parse_pid, pid_is_protected_for_os, ps_args, signal_args};

const ALLOWLISTED_PROGRAMS: &[&str] = &["ps", "kill", "tasklist", "taskkill"];

struct KillProcessPlugin;

impl SparkGuestPlugin for KillProcessPlugin {
    fn info() -> PluginInfo {
        PluginInfo {
            id: "kill-process".to_owned(),
            name: "Kill Process".to_owned(),
            version: env!("CARGO_PKG_VERSION").to_owned(),
            description: "Find and terminate running processes".to_owned(),
            default_trigger: "kill".to_owned(),
            icon_key: "process".to_owned(),
            accent_hex: "#FF453A".to_owned(),
            placeholder: "Search processes by name, PID, or command line".to_owned(),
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
    let os = match listed_os(host) {
        Ok(os) => os,
        Err(err) => return Ok(vec![guide_item("Unable to list processes", &err)]),
    };
    let windows = os == "windows";
    let (program, args) = if windows {
        (
            "tasklist",
            vec!["/FO".to_owned(), "CSV".to_owned(), "/NH".to_owned()],
        )
    } else {
        ("ps", ps_args())
    };
    let response = match run_exec(host, program, args) {
        Ok(response) => response,
        Err(err) => {
            if host.is_canceled() {
                return Ok(Vec::new());
            }
            return Ok(vec![guide_item("Unable to list processes", &err)]);
        }
    };
    if host.is_canceled() {
        return Ok(Vec::new());
    }
    if response.exit_code != 0 {
        let stderr = String::from_utf8_lossy(&response.stderr);
        return Ok(vec![guide_item("Unable to list processes", &stderr)]);
    }
    let stdout = String::from_utf8_lossy(&response.stdout);
    let rows = parse_listing(&stdout, windows);
    let limit = if input.limit == 0 {
        50
    } else {
        (input.limit as usize).min(200)
    };
    Ok(items_from_processes_for_os(
        &rows,
        search_text(&input),
        limit,
        os,
    ))
}

pub fn execute_with(
    host: &impl HostApi,
    action_id: &str,
    payload: &str,
) -> Result<ActionOutcome, String> {
    if host.is_canceled() {
        return Err("cancelled".to_owned());
    }
    let pid = parse_pid(payload)?;
    let force = match action_id {
        "term" => false,
        "kill" => true,
        other => return Err(format!("unsupported kill action `{other}`")),
    };
    // Check universal protected PIDs before touching host context so PID 0/1/self fail fast.
    if rows::pid_is_protected(pid) {
        return Err(format!("refusing to signal pid {pid}"));
    }
    let os = listed_os(host)?;
    if pid_is_protected_for_os(os, pid) {
        return Err(format!("refusing to signal pid {pid}"));
    }
    let (program, args) = signal_args(os, pid, force);
    let response = run_exec(host, program, args)?;
    if response.exit_code != 0 {
        return Err(command_error(program, &response.stderr));
    }
    let signal = if force { "SIGKILL" } else { "SIGTERM" };
    Ok(ActionOutcome {
        close_launcher: false,
        toast: Some(format!("Sent {signal} to {pid}")),
        copy_text: None,
        open_url: None,
        replace_query: None,
        refresh_results: true,
    })
}

fn listed_os(host: &impl HostApi) -> Result<&'static str, String> {
    let context = host.get_context()?;
    let raw = context.os;
    let normalized = raw.trim().to_ascii_lowercase();
    match normalized.as_str() {
        "macos" | "darwin" | "mac" => Ok("macos"),
        "linux" | "freebsd" | "openbsd" | "netbsd" => Ok("linux"),
        "windows" | "win32" | "win" => Ok("windows"),
        _ => Err(format!("unsupported os `{raw}`")),
    }
}

pub(crate) fn validate_exec(program: &str, args: &[String]) -> Result<(), String> {
    if program.is_empty()
        || program.starts_with('-')
        || program.contains(['/', '\\'])
        || !ALLOWLISTED_PROGRAMS.contains(&program)
    {
        return Err(format!("refusing non-allowlisted command `{program}`"));
    }
    for arg in args {
        if arg.is_empty()
            || arg
                .chars()
                .any(|ch| ch.is_control() || matches!(ch, '\u{2028}' | '\u{2029}'))
        {
            return Err("refusing unsafe process command argument".to_owned());
        }
    }
    Ok(())
}

fn run_exec(host: &impl HostApi, program: &str, args: Vec<String>) -> Result<ExecResponse, String> {
    validate_exec(program, &args)?;
    host.exec_command(&ExecRequest {
        program: program.to_owned(),
        args,
        cwd: None,
        env: Vec::new(),
        stdin: None,
        timeout_ms: Some(5_000),
    })
}

fn command_error(program: &str, stderr: &[u8]) -> String {
    let detail = String::from_utf8_lossy(stderr);
    let detail = detail.trim();
    if detail.is_empty() {
        format!("{program} exited with an error")
    } else {
        format!(
            "{program} exited with an error: {}",
            truncate_chars(detail, 180)
        )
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

spark_plugin_guest::export_spark_plugin!(KillProcessPlugin);
