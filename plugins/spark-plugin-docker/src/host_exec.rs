//! Allowlisted `docker` / `podman` argv execution. Program names stay bare.

use spark_plugin_guest::{ExecRequest, ExecResponse, HostApi};

use crate::model::{LIST_TIMEOUT_MS, MUTATION_TIMEOUT_MS};

const CLI_CANDIDATES: [&str; 2] = ["docker", "podman"];

pub(crate) struct CommandOutput {
    pub stdout: String,
    pub stderr: String,
    pub ok: bool,
}

pub(crate) fn detect_cli(host: &impl HostApi) -> Option<&'static str> {
    CLI_CANDIDATES
        .into_iter()
        .find(|program| version_ok(host, program))
}

fn version_ok(host: &impl HostApi, program: &str) -> bool {
    match host.exec_command(&request(
        program,
        vec!["version".to_owned()],
        LIST_TIMEOUT_MS,
    )) {
        Ok(response) => response.exit_code == 0,
        Err(_) => false,
    }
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
    let response = host.exec_command(&request(program, args, timeout_ms))?;
    Ok(decode(response))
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
            crate::model::truncate_chars(detail, 180)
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
