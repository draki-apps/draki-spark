//! Terminal launchers built as argv. AppleScript and PowerShell only quote validated tokens.

use spark_plugin_guest::{ExecRequest, HostApi};

use crate::host_exec::request;
use crate::model::{HostOs, MacTerminal};

const TERMINAL_TIMEOUT_MS: u64 = 8_000;
const GNOME_TERMINALS: &[&str] = &["ptyxis", "kgx", "gnome-terminal"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Launch {
    pub program: String,
    pub args: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum WindowsTerminal {
    Wt,
    Pwsh,
    PowerShell,
    Cmd,
}

pub(crate) fn launch_for_host(
    host: &impl HostApi,
    os: HostOs,
    cli_argv: &[String],
) -> Result<Launch, String> {
    if host.is_canceled() {
        return Err("cancelled".to_owned());
    }
    validate_argv(cli_argv)?;
    match os {
        HostOs::Macos => macos_terminal_command(MacTerminal::TerminalApp, cli_argv),
        HostOs::Linux => Ok(linux_terminal_command(&linux_terminal(host), cli_argv)),
        HostOs::Windows => windows_launch_command(windows_terminal(host), cli_argv),
    }
}

pub(crate) fn spawn_launch(host: &impl HostApi, launch: &Launch) -> Result<(), String> {
    let allow_empty_title = launch.program == "cmd"
        && launch.args.len() >= 3
        && launch.args[0] == "/C"
        && launch.args[1] == "start";
    crate::host_exec::validate_program_and_args(&launch.program, &launch.args, allow_empty_title)?;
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
    let bare = normalize_program_name(program);
    let mut args = Vec::with_capacity(cli_argv.len() + 1);
    args.push(linux_command_flag(&bare).to_owned());
    args.extend(cli_argv.iter().cloned());
    Launch {
        program: bare,
        args,
    }
}

pub(crate) fn windows_terminal_command(use_wt: bool, cli_argv: &[String]) -> Launch {
    if use_wt {
        let mut args = vec![
            "-w".to_owned(),
            "0".to_owned(),
            "new-tab".to_owned(),
            "--".to_owned(),
        ];
        args.extend(cli_argv.iter().cloned());
        return Launch {
            program: "wt".to_owned(),
            args,
        };
    }
    let mut args = vec!["/C".to_owned(), "start".to_owned(), String::new()];
    args.extend(cli_argv.iter().cloned());
    Launch {
        program: "cmd".to_owned(),
        args,
    }
}

pub(crate) fn windows_launch_command(
    terminal: WindowsTerminal,
    cli_argv: &[String],
) -> Result<Launch, String> {
    match terminal {
        WindowsTerminal::Wt => Ok(windows_terminal_command(true, cli_argv)),
        WindowsTerminal::Pwsh => powershell_launch("pwsh", cli_argv),
        WindowsTerminal::PowerShell => powershell_launch("powershell", cli_argv),
        WindowsTerminal::Cmd => Ok(windows_terminal_command(false, cli_argv)),
    }
}

fn powershell_launch(program: &str, cli_argv: &[String]) -> Result<Launch, String> {
    validate_argv(cli_argv)?;
    let joined = cli_argv
        .iter()
        .map(|arg| powershell_single_quote(arg))
        .collect::<Vec<_>>()
        .join(" ");
    Ok(Launch {
        program: program.to_owned(),
        args: vec![
            "-NoExit".to_owned(),
            "-Command".to_owned(),
            format!("& {joined}"),
        ],
    })
}

fn linux_terminal(host: &impl HostApi) -> String {
    if let Ok(ctx) = host.get_context()
        && let Some(app) = ctx.frontmost_app.as_deref()
        && let Some(hinted) = gnome_terminal_from_hint(app)
        && program_available(host, hinted)
    {
        return hinted.to_owned();
    }
    for candidate in GNOME_TERMINALS {
        if program_available(host, candidate) {
            return (*candidate).to_owned();
        }
    }
    "xterm".to_owned()
}

fn gnome_terminal_from_hint(hint: &str) -> Option<&'static str> {
    let lower = hint.trim().to_ascii_lowercase();
    if lower.contains("ptyxis") {
        Some("ptyxis")
    } else if lower.contains("kgx") || lower.contains("console") {
        Some("kgx")
    } else if lower.contains("gnome-terminal") || lower.contains("gnome terminal") {
        Some("gnome-terminal")
    } else {
        None
    }
}

fn windows_terminal(host: &impl HostApi) -> WindowsTerminal {
    if windows_program_available(host, "wt") {
        WindowsTerminal::Wt
    } else if windows_program_available(host, "pwsh") {
        WindowsTerminal::Pwsh
    } else if windows_program_available(host, "powershell") {
        WindowsTerminal::PowerShell
    } else {
        WindowsTerminal::Cmd
    }
}

fn program_available(host: &impl HostApi, program: &str) -> bool {
    host.exec_command(&request(
        program,
        vec!["--version".to_owned()],
        TERMINAL_TIMEOUT_MS,
    ))
    .is_ok_and(|response| response.exit_code == 0)
}

fn windows_program_available(host: &impl HostApi, program: &str) -> bool {
    host.exec_command(&request(
        "cmd",
        vec!["/C".to_owned(), "where".to_owned(), program.to_owned()],
        TERMINAL_TIMEOUT_MS,
    ))
    .is_ok_and(|response| response.exit_code == 0)
}

fn validate_argv(args: &[String]) -> Result<(), String> {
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
    Ok(())
}

pub(crate) fn shell_join(args: &[String]) -> Result<String, String> {
    validate_argv(args)?;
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

pub(crate) fn powershell_single_quote(arg: &str) -> String {
    format!("'{}'", arg.replace('\'', "''"))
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

fn normalize_program_name(program: &str) -> String {
    let name = program.rsplit(['/', '\\']).next().unwrap_or(program);
    let lower = name.to_ascii_lowercase();
    lower.strip_suffix(".exe").unwrap_or(&lower).to_owned()
}

fn linux_command_flag(program: &str) -> &'static str {
    if matches!(program, "gnome-terminal" | "kgx" | "ptyxis") {
        "--"
    } else {
        "-e"
    }
}

fn exec_request(launch: &Launch) -> ExecRequest {
    request(&launch.program, launch.args.clone(), TERMINAL_TIMEOUT_MS)
}
