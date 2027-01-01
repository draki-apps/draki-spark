use spark_plugin_guest::{ExecRequest, ExecResponse, HostApi};

use crate::model::PortRow;
use crate::parse::{parse_lsof_output, parse_netstat_output, parse_ss_output};

const TIMEOUT_MS: u64 = 5_000;

pub(crate) fn discover_ports(host: &impl HostApi, os: &str) -> Result<Vec<PortRow>, String> {
    match os.trim().to_ascii_lowercase().as_str() {
        "macos" => discover_macos(host),
        "linux" => discover_linux(host),
        "windows" => discover_windows(host),
        _ => Ok(Vec::new()),
    }
}

fn discover_macos(host: &impl HostApi) -> Result<Vec<PortRow>, String> {
    let response = run(host, "lsof", &["-nP", "-iTCP", "-sTCP:LISTEN", "-iUDP"])?;
    Ok(parse_lsof_output(&stdout_text(&response)))
}

fn discover_linux(host: &impl HostApi) -> Result<Vec<PortRow>, String> {
    match host.exec_command(&request("ss", &["-tlnpH"])) {
        Ok(response) if response.exit_code == 0 => Ok(parse_ss_output(&stdout_text(&response))),
        Ok(_) => {
            if host.is_canceled() {
                return Err("canceled".to_owned());
            }
            discover_linux_lsof(host)
        }
        Err(err) => {
            let message = err.to_ascii_lowercase();
            if host.is_canceled() || message.contains("cancel") || message.contains("timed out") {
                return Err(err);
            }
            discover_linux_lsof(host)
        }
    }
}

fn discover_linux_lsof(host: &impl HostApi) -> Result<Vec<PortRow>, String> {
    let response = run(host, "lsof", &["-nP", "-iTCP", "-sTCP:LISTEN"])?;
    Ok(parse_lsof_output(&stdout_text(&response)))
}

fn discover_windows(host: &impl HostApi) -> Result<Vec<PortRow>, String> {
    let response = run(host, "netstat", &["-ano", "-p", "TCP"])?;
    if host.is_canceled() {
        return Err("canceled".to_owned());
    }
    let names = match host.exec_command(&request("tasklist", &["/FO", "CSV", "/NH"])) {
        Ok(output) if output.exit_code == 0 => stdout_text(&output),
        _ => String::new(),
    };
    Ok(parse_netstat_output(&stdout_text(&response), &names))
}

fn run(host: &impl HostApi, program: &str, args: &[&str]) -> Result<ExecResponse, String> {
    let response = host.exec_command(&request(program, args))?;
    if response.exit_code != 0 {
        return Err(command_error(program, &response));
    }
    Ok(response)
}

pub(crate) fn request(program: &str, args: &[&str]) -> ExecRequest {
    ExecRequest {
        program: program.to_owned(),
        args: args.iter().map(|arg| (*arg).to_owned()).collect(),
        cwd: None,
        env: Vec::new(),
        stdin: None,
        timeout_ms: Some(TIMEOUT_MS),
    }
}

fn stdout_text(response: &ExecResponse) -> String {
    String::from_utf8_lossy(&response.stdout).into_owned()
}

pub(crate) fn command_error(program: &str, response: &ExecResponse) -> String {
    let detail = String::from_utf8_lossy(&response.stderr);
    let detail = detail.trim();
    if detail.is_empty() {
        format!("{program} exited with an error")
    } else {
        format!(
            "{program} exited with an error: {}",
            crate::model::truncate_chars(detail, 180)
        )
    }
}
