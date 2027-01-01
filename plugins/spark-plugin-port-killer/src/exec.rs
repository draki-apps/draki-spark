use spark_plugin_guest::{ActionOutcome, ExecRequest, HostApi};

use crate::discover::{command_error, request};

pub(crate) fn execute_with(
    host: &impl HostApi,
    action_id: &str,
    payload: &str,
) -> Result<ActionOutcome, String> {
    if host.is_canceled() {
        return Err("canceled".to_owned());
    }
    let pid = parse_pid(payload)?;
    if pid_is_protected(pid) {
        return Err(format!("refusing to signal pid {pid}"));
    }
    let force = match action_id {
        "term" => false,
        "kill" => true,
        other => return Err(format!("unsupported port action `{other}`")),
    };
    let command = signal_request(host, pid, force)?;
    let response = host.exec_command(&command)?;
    if response.exit_code != 0 {
        return Err(command_error(&command.program, &response));
    }
    Ok(ActionOutcome {
        close_launcher: false,
        toast: Some(termination_toast(force, pid)),
        copy_text: None,
        open_url: None,
        replace_query: None,
        refresh_results: true,
    })
}

fn parse_pid(payload: &str) -> Result<u32, String> {
    let trimmed = payload.trim();
    if trimmed.is_empty() || !trimmed.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err("invalid pid".to_owned());
    }
    trimmed.parse::<u32>().map_err(|_| "invalid pid".to_owned())
}

fn pid_is_protected(pid: u32) -> bool {
    #[cfg(not(target_arch = "wasm32"))]
    {
        pid <= 1 || pid == std::process::id()
    }
    #[cfg(target_arch = "wasm32")]
    {
        pid <= 1
    }
}

fn signal_request(host: &impl HostApi, pid: u32, force: bool) -> Result<ExecRequest, String> {
    let os = host.get_context().map(|context| context.os)?;
    let pid_text = pid.to_string();
    let request = if os.trim().eq_ignore_ascii_case("windows") {
        if force {
            request("taskkill", &["/F", "/PID", &pid_text])
        } else {
            request("taskkill", &["/PID", &pid_text])
        }
    } else {
        let signal = if force { "-KILL" } else { "-TERM" };
        request("kill", &[signal, &pid_text])
    };
    Ok(request)
}

pub(crate) fn termination_toast(force: bool, pid: u32) -> String {
    let signal = if force { "SIGKILL" } else { "SIGTERM" };
    format!("Freed port via {signal} (PID {pid})")
}
