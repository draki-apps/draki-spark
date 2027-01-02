//! Allowlisted `docker` / `podman` argv execution. Program names stay bare.

use spark_plugin_guest::{ExecRequest, ExecResponse, HostApi};

use crate::model::{LIST_TIMEOUT_MS, MUTATION_TIMEOUT_MS, truncate_chars};

pub(crate) const CLI_CANDIDATES: [&str; 2] = ["docker", "podman"];
const ALLOWLISTED_PROGRAMS: &[&str] = &[
    "docker",
    "podman",
    "osascript",
    "open",
    "ptyxis",
    "kgx",
    "gnome-terminal",
    "xterm",
    "wt",
    "powershell",
    "pwsh",
    "cmd",
];

pub(crate) struct CommandOutput {
    pub stdout: String,
    pub stderr: String,
    pub ok: bool,
}

pub(crate) fn installed_clis(host: &impl HostApi) -> Vec<&'static str> {
    CLI_CANDIDATES
        .into_iter()
        .filter(|program| cli_binary_present(host, program))
        .collect()
}

pub(crate) fn detect_cli(host: &impl HostApi) -> Option<&'static str> {
    for program in CLI_CANDIDATES {
        if engine_ready(host, program) {
            return Some(program);
        }
    }
    installed_clis(host).into_iter().next()
}

fn engine_ready(host: &impl HostApi, program: &str) -> bool {
    run_checked(host, program, vec!["version".to_owned()], LIST_TIMEOUT_MS).is_ok_and(|out| out.ok)
}

fn cli_binary_present(host: &impl HostApi, program: &str) -> bool {
    run_checked(host, program, vec!["--version".to_owned()], LIST_TIMEOUT_MS)
        .is_ok_and(|out| out.ok)
}

pub(crate) fn run_listing(
    host: &impl HostApi,
    program: &str,
    args: Vec<String>,
) -> Result<CommandOutput, String> {
    run_checked(host, program, args, LIST_TIMEOUT_MS)
}

pub(crate) fn run_mutation(
    host: &impl HostApi,
    program: &str,
    args: Vec<String>,
) -> Result<CommandOutput, String> {
    run_checked(host, program, args, MUTATION_TIMEOUT_MS)
}

fn run_checked(
    host: &impl HostApi,
    program: &str,
    args: Vec<String>,
    timeout_ms: u64,
) -> Result<CommandOutput, String> {
    let req = checked_request(program, args, timeout_ms)?;
    let response = host.exec_command(&req)?;
    Ok(decode(response))
}

pub(crate) fn validate_program_and_args(
    program: &str,
    args: &[String],
    allow_empty_arg: bool,
) -> Result<(), String> {
    if program.is_empty()
        || program.starts_with('-')
        || program.contains(['/', '\\'])
        || has_unsafe_chars(program)
        || !ALLOWLISTED_PROGRAMS.contains(&program)
    {
        return Err(format!(
            "refusing to execute non-allowlisted program `{program}`"
        ));
    }
    for arg in args {
        if (!allow_empty_arg && arg.is_empty()) || has_unsafe_chars(arg) {
            return Err("refusing to execute command with unsafe argument".to_owned());
        }
    }
    Ok(())
}

fn has_unsafe_chars(value: &str) -> bool {
    value.chars().any(|ch| {
        !matches!(ch, '\t' | '\n') && (ch.is_control() || matches!(ch, '\u{2028}' | '\u{2029}'))
    })
}

pub(crate) fn checked_request(
    program: &str,
    args: Vec<String>,
    timeout_ms: u64,
) -> Result<ExecRequest, String> {
    validate_program_and_args(program, &args, false)?;
    Ok(request(program, args, timeout_ms))
}

pub(crate) fn request(program: &str, args: Vec<String>, timeout_ms: u64) -> ExecRequest {
    ExecRequest {
        program: program.to_owned(),
        args,
        cwd: None,
        env: Vec::new(),
        stdin: None,
        timeout_ms: Some(timeout_ms),
    }
}

fn decode(response: ExecResponse) -> CommandOutput {
    CommandOutput {
        stdout: String::from_utf8_lossy(&response.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&response.stderr).into_owned(),
        ok: response.exit_code == 0,
    }
}

pub(crate) fn command_error(program: &str, output: &CommandOutput) -> String {
    let detail = output.stderr.trim();
    if detail.is_empty() {
        format!("{program} exited with an error")
    } else {
        format!(
            "{program} exited with an error: {}",
            truncate_chars(detail, 180)
        )
    }
}

pub(crate) fn container_list_args() -> Vec<String> {
    [
        "ps",
        "-a",
        "--no-trunc",
        "--format",
        crate::model::CONTAINER_FORMAT,
    ]
    .into_iter()
    .map(str::to_owned)
    .collect()
}

pub(crate) fn image_list_args() -> Vec<String> {
    ["images", "--format", crate::model::IMAGE_FORMAT]
        .into_iter()
        .map(str::to_owned)
        .collect()
}
