//! Signal plans and protected-pid checks. Unix uses `kill`; Windows uses `taskkill`.

use super::model::HostOs;

pub(crate) fn parse_pid(payload: &str) -> Result<u32, String> {
    let trimmed = payload.trim();
    if trimmed.is_empty() || !trimmed.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err("invalid pid".to_owned());
    }
    trimmed.parse::<u32>().map_err(|_| "invalid pid".to_owned())
}

pub(crate) fn pid_is_protected(pid: u32) -> bool {
    pid <= 1 || current_process_id().is_some_and(|self_pid| pid == self_pid)
}

fn current_process_id() -> Option<u32> {
    #[cfg(target_arch = "wasm32")]
    {
        None
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        Some(std::process::id())
    }
}

pub(crate) fn plan_signal(
    os: HostOs,
    action_id: &str,
    pid: u32,
) -> Result<(&'static str, String), String> {
    match os {
        HostOs::Windows => windows_plan_signal(action_id, pid),
        HostOs::Macos | HostOs::Linux => unix_plan_signal(action_id, pid),
    }
}

pub(crate) fn unix_plan_signal(
    action_id: &str,
    pid: u32,
) -> Result<(&'static str, String), String> {
    match action_id {
        "term" => Ok(("TERM", format!("Sent SIGTERM to PID {pid}"))),
        "kill" => Ok(("KILL", format!("Sent SIGKILL to PID {pid}"))),
        "stop" => Ok(("STOP", format!("Suspended PID {pid} (SIGSTOP)"))),
        "cont" => Ok(("CONT", format!("Resumed PID {pid} (SIGCONT)"))),
        other => Err(format!("unsupported process action `{other}`")),
    }
}

pub(crate) fn windows_plan_signal(
    action_id: &str,
    pid: u32,
) -> Result<(&'static str, String), String> {
    match action_id {
        "term" => Ok(("TERM", format!("Stopped PID {pid}"))),
        "kill" => Ok(("KILL", format!("Force killed PID {pid}"))),
        "stop" | "cont" => Err(
            "suspend and resume are not supported on Windows (use end task or force kill)"
                .to_owned(),
        ),
        other => Err(format!("unsupported process action `{other}`")),
    }
}
