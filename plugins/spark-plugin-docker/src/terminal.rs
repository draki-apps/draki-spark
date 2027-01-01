//! Terminal launchers built as argv. AppleScript only quotes a validated shell line.

use spark_plugin_guest::{ExecRequest, HostApi};

use crate::host_exec::request;
use crate::model::{HostOs, MacTerminal};

const TERMINAL_TIMEOUT_MS: u64 = 8_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Launch {
    pub program: String,
    pub args: Vec<String>,
}

pub(crate) fn launch_for_host(
    host: &impl HostApi,
    os: HostOs,
    cli_argv: &[String],
) -> Result<Launch, String> {
    if host.is_canceled() {
        return Err("cancelled".to_owned());
    }
    match os {
        HostOs::Macos => macos_terminal_command(MacTerminal::TerminalApp, cli_argv),
        HostOs::Linux => Ok(linux_terminal_command(&linux_terminal(host), cli_argv)),
        HostOs::Windows => Ok(windows_terminal_command(find_wt(host), cli_argv)),
    }
}

pub(crate) fn spawn_launch(host: &impl HostApi, launch: &Launch) -> Result<(), String> {
    host.spawn_detached(&exec_request(launch))
}

pub(crate) fn macos_terminal_command(
    terminal: MacTerminal,
    cli_argv: &[String],
) -> Result<Launch, String> {
    let shell_line = shell_join(cli_argv)?;
    let script = match terminal {
        MacTerminal::TerminalApp => format!(
            "tell application \"Terminal\"\nactivate\ndo script {}\nend tell",
            applescript_string(&shell_line)
        ),
    };
    Ok(Launch {
        program: "osascript".to_owned(),
        args: vec!["-e".to_owned(), script],
    })
}

pub(crate) fn linux_terminal_command(program: &str, cli_argv: &[String]) -> Launch {
    let mut args = Vec::with_capacity(cli_argv.len() + 1);
    args.push(linux_command_flag(program).to_owned());
    args.extend(cli_argv.iter().cloned());
    Launch {
        program: program.to_owned(),
        args,
    }
}

pub(crate) fn windows_terminal_command(use_wt: bool, cli_argv: &[String]) -> Launch {
    if use_wt {
        return Launch {
            program: "wt".to_owned(),
            args: cli_argv.to_vec(),
        };
    }
    let mut args = vec!["/C".to_owned(), "start".to_owned(), String::new()];
    args.extend(cli_argv.iter().cloned());
    Launch {
        program: "cmd".to_owned(),
        args,
    }
}

fn linux_terminal(host: &impl HostApi) -> String {
    if program_available(host, "gnome-terminal") {
        "gnome-terminal".to_owned()
    } else {
        "xterm".to_owned()
    }
}

fn find_wt(host: &impl HostApi) -> bool {
    program_available(host, "wt")
}

fn program_available(host: &impl HostApi, program: &str) -> bool {
    host.exec_command(&request(
        program,
        vec!["--version".to_owned()],
        TERMINAL_TIMEOUT_MS,
    ))
    .is_ok_and(|response| response.exit_code == 0)
}

pub(crate) fn shell_join(args: &[String]) -> Result<String, String> {
    if args.is_empty()
        || args.iter().any(|arg| {
            arg.is_empty()
                || arg
                    .chars()
                    .any(|ch| ch.is_control() || ch == '\u{2028}' || ch == '\u{2029}')
        })
    {
        return Err("refusing to launch a terminal command with unsafe arguments".to_owned());
    }
    Ok(args
        .iter()
        .map(|arg| shell_single_quote(arg))
        .collect::<Vec<_>>()
        .join(" "))
}

pub(crate) fn shell_single_quote(arg: &str) -> String {
    let mut quoted = String::from("'");
    for ch in arg.chars() {
        if ch == '\'' {
            quoted.push_str("'\\''");
        } else {
            quoted.push(ch);
        }
    }
    quoted.push('\'');
    quoted
}

pub(crate) fn applescript_string(value: &str) -> String {
    let mut escaped = String::from("\"");
    for ch in value.chars() {
        match ch {
            '\\' => escaped.push_str("\\\\"),
            '"' => escaped.push_str("\\\""),
            '\n' | '\r' => escaped.push(' '),
            _ => escaped.push(ch),
        }
    }
    escaped.push('"');
    escaped
}

fn linux_command_flag(program: &str) -> &'static str {
    let name = program.rsplit(['/', '\\']).next().unwrap_or(program);
    let name = name.strip_suffix(".exe").unwrap_or(name);
    if name == "gnome-terminal" { "--" } else { "-e" }
}

fn exec_request(launch: &Launch) -> ExecRequest {
    request(&launch.program, launch.args.clone(), TERMINAL_TIMEOUT_MS)
}
