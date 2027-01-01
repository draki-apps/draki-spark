use spark_plugin_guest::{ExecRequest, ExecResponse, HostApi};

/// Per-command budget while resolving summon context (the host caps the whole call too).
pub(crate) const CONTEXT_TIMEOUT_MS: u64 = 150;
/// Per-command budget for the interactive `tmux` trigger and actions.
pub(crate) const QUERY_TIMEOUT_MS: u64 = 1_500;

pub(crate) fn request(program: &str, args: &[&str], timeout_ms: u64) -> ExecRequest {
    ExecRequest {
        program: program.to_owned(),
        args: args.iter().map(|arg| (*arg).to_owned()).collect(),
        cwd: None,
        env: Vec::new(),
        stdin: None,
        timeout_ms: Some(timeout_ms),
    }
}

/// Runs `program` and returns stdout when it exits with status 0.
pub(crate) fn run_ok(
    host: &impl HostApi,
    program: &str,
    args: &[&str],
    timeout_ms: u64,
) -> Result<String, String> {
    let response = host.exec_command(&request(program, args, timeout_ms))?;
    if response.exit_code != 0 {
        return Err(command_error(program, &response));
    }
    Ok(String::from_utf8_lossy(&response.stdout).into_owned())
}

fn command_error(program: &str, response: &ExecResponse) -> String {
    let stderr = String::from_utf8_lossy(&response.stderr);
    let detail = stderr.trim();
    if detail.is_empty() {
        format!("{program} exited with status {}", response.exit_code)
    } else {
        format!("{program}: {detail}")
    }
}
