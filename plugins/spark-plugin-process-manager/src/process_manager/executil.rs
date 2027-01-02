//! Allowlisted host commands. Programs stay bare names so the exec policy accepts them.

use spark_plugin_guest::{ExecRequest, ExecResponse, HostApi};

use super::model::HostOs;
use super::names::truncate_chars;

const TIMEOUT_MS: u64 = 5_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Ran {
    pub program: String,
    pub args: Vec<String>,
    pub stdout: String,
    pub stderr: String,
    pub exit_code: i32,
}

pub(crate) fn run(
    host: &impl HostApi,
    program: &str,
    args: impl IntoIterator<Item = impl Into<String>>,
) -> Result<Ran, String> {
    let args: Vec<String> = args.into_iter().map(Into::into).collect();
    let response = host.exec_command(&ExecRequest {
        program: program.to_owned(),
        args: args.clone(),
        cwd: None,
        env: Vec::new(),
        stdin: None,
        timeout_ms: Some(TIMEOUT_MS),
    })?;
    Ok(from_response(program, args, response))
}

fn from_response(program: &str, args: Vec<String>, response: ExecResponse) -> Ran {
    Ran {
        program: program.to_owned(),
        args,
        stdout: String::from_utf8_lossy(&response.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&response.stderr).into_owned(),
        exit_code: response.exit_code,
    }
}

pub(crate) fn listing_argv(os: HostOs) -> (&'static str, Vec<String>) {
    match os {
        HostOs::Windows => (
            "tasklist",
            vec![
                "/FO".to_owned(),
                "CSV".to_owned(),
                "/NH".to_owned(),
                "/V".to_owned(),
            ],
        ),
        HostOs::Macos | HostOs::Linux => (
            "ps",
            vec![
                "-axo".to_owned(),
                "pid=,ppid=,user=,pcpu=,pmem=,rss=,etime=,state=,args=".to_owned(),
            ],
        ),
    }
}

pub(crate) fn signal_argv(os: HostOs, pid: u32, signal: &str) -> (&'static str, Vec<String>) {
    let pid = pid.to_string();
    match os {
        HostOs::Windows if signal == "KILL" => {
            ("taskkill", vec!["/F".to_owned(), "/PID".to_owned(), pid])
        }
        HostOs::Windows => ("taskkill", vec!["/PID".to_owned(), pid]),
        HostOs::Macos | HostOs::Linux => ("kill", vec![format!("-{signal}"), pid]),
    }
}

pub(crate) fn command_error(program: &str, output: &Ran) -> String {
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
