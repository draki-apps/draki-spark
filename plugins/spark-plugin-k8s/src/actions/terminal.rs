//! Terminal openers. Programs are bare allowlisted names; argv is passed as separate args.

use spark_plugin_guest::{ExecRequest, HostApi};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ShellCommand {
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

pub(crate) fn terminal_launch_for_host(
    host: &impl HostApi,
    os: &str,
    hint: Option<&str>,
    argv: &[String],
) -> ShellCommand {
    let parsed_os = normalize_os(os);
    let resolved_env = match parsed_os {
        HostOs::Macos => None,
        HostOs::Linux => hint
            .and_then(linux_hint_program)
            .filter(|cand| program_available(host, cand))
            .or_else(|| {
                ["ptyxis", "kgx", "gnome-terminal"]
                    .into_iter()
                    .find(|cand| program_available(host, cand))
            }),
        HostOs::Windows => hint
            .and_then(windows_hint_binary)
            .filter(|cand| *cand == "cmd" || windows_program_available(host, cand))
            .or_else(|| {
                ["wt", "pwsh", "powershell"]
                    .into_iter()
                    .find(|cand| windows_program_available(host, cand))
            }),
    };
    let has_gnome_terminal = resolved_env == Some("gnome-terminal");
    let has_wt = resolved_env == Some("wt");
    terminal_shell_command(parsed_os, resolved_env, has_gnome_terminal, has_wt, argv)
}

pub(crate) fn terminal_shell_command(
    os: HostOs,
    terminal_env: Option<&str>,
    has_gnome_terminal: bool,
    has_windows_terminal: bool,
    argv: &[String],
) -> ShellCommand {
    match os {
        HostOs::Macos => macos_terminal(argv),
        HostOs::Linux => linux_with(terminal_env, has_gnome_terminal, argv),
        HostOs::Windows => {
            if let Some(env_val) = terminal_env
                && let Some(win) = windows_hint_program(env_val)
            {
                return windows_command(win, argv);
            }
            windows_with(has_windows_terminal, argv)
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum HostOs {
    Macos,
    Linux,
    Windows,
}

pub(crate) fn normalize_os(os: &str) -> HostOs {
    match os.trim().to_ascii_lowercase().as_str() {
        "macos" | "darwin" | "mac" => HostOs::Macos,
        "windows" | "win32" => HostOs::Windows,
        _ => HostOs::Linux,
    }
}

fn program_available(host: &impl HostApi, program: &str) -> bool {
    let args = vec!["--version".to_owned()];
    if super::validate_exec_request(program, &args).is_err() {
        return false;
    }
    host.exec_command(&ExecRequest {
        program: program.to_owned(),
        args,
        cwd: None,
        env: Vec::new(),
        stdin: None,
        timeout_ms: Some(2_000),
    })
    .is_ok_and(|res| res.exit_code == 0)
}

fn windows_program_available(host: &impl HostApi, program: &str) -> bool {
    let args = vec!["/C".to_owned(), "where".to_owned(), program.to_owned()];
    if super::validate_exec_request("cmd", &args).is_err() {
        return false;
    }
    host.exec_command(&ExecRequest {
        program: "cmd".to_owned(),
        args,
        cwd: None,
        env: Vec::new(),
        stdin: None,
        timeout_ms: Some(2_000),
    })
    .is_ok_and(|res| res.exit_code == 0)
}

fn linux_hint_program(hint: &str) -> Option<&'static str> {
    let lower = program_name(hint);
    if lower.contains("ptyxis") {
        Some("ptyxis")
    } else if lower.contains("kgx") || lower.contains("console") {
        Some("kgx")
    } else if lower.contains("gnome-terminal") || lower.contains("gnome terminal") {
        Some("gnome-terminal")
    } else if lower == "xterm" {
        Some("xterm")
    } else {
        None
    }
}

fn windows_hint_binary(hint: &str) -> Option<&'static str> {
    match windows_hint_program(hint)? {
        WindowsTerminal::Wt => Some("wt"),
        WindowsTerminal::Pwsh => Some("pwsh"),
        WindowsTerminal::PowerShell => Some("powershell"),
        WindowsTerminal::Cmd => Some("cmd"),
    }
}

fn windows_hint_program(hint: &str) -> Option<WindowsTerminal> {
    let lower = program_name(hint);
    if lower == "wt" || lower.contains("windowsterminal") || lower.contains("windows terminal") {
        Some(WindowsTerminal::Wt)
    } else if lower == "pwsh" {
        Some(WindowsTerminal::Pwsh)
    } else if lower == "powershell" {
        Some(WindowsTerminal::PowerShell)
    } else if lower == "cmd" {
        Some(WindowsTerminal::Cmd)
    } else {
        None
    }
}

fn linux_with(
    terminal_env: Option<&str>,
    has_gnome_terminal: bool,
    argv: &[String],
) -> ShellCommand {
    let preferred = terminal_env
        .map(str::trim)
        .filter(|value| !value.is_empty());
    let program = if let Some(program) = preferred {
        bare_program(program)
    } else if has_gnome_terminal {
        "gnome-terminal".to_owned()
    } else {
        "xterm".to_owned()
    };
    linux_command(&program, argv)
}

pub(crate) fn linux_command(program: &str, argv: &[String]) -> ShellCommand {
    let bare = bare_program(program);
    let flag = if matches!(bare.as_str(), "gnome-terminal" | "kgx" | "ptyxis") {
        "--"
    } else {
        "-e"
    };
    let mut args = vec![flag.to_owned()];
    args.extend(argv.iter().cloned());
    ShellCommand {
        program: bare,
        args,
    }
}

fn windows_with(has_windows_terminal: bool, argv: &[String]) -> ShellCommand {
    windows_command(
        if has_windows_terminal {
            WindowsTerminal::Wt
        } else {
            WindowsTerminal::Cmd
        },
        argv,
    )
}

pub(crate) fn windows_command(terminal: WindowsTerminal, argv: &[String]) -> ShellCommand {
    match terminal {
        WindowsTerminal::Wt => {
            let mut args = vec![
                "-w".to_owned(),
                "0".to_owned(),
                "new-tab".to_owned(),
                "--".to_owned(),
            ];
            args.extend(argv.iter().cloned());
            ShellCommand {
                program: "wt".to_owned(),
                args,
            }
        }
        WindowsTerminal::Pwsh | WindowsTerminal::PowerShell => {
            let program = if matches!(terminal, WindowsTerminal::Pwsh) {
                "pwsh"
            } else {
                "powershell"
            };
            let quoted = argv
                .iter()
                .map(|arg| format!("'{}'", arg.replace('\'', "''")))
                .collect::<Vec<_>>()
                .join(" ");
            ShellCommand {
                program: program.to_owned(),
                args: vec![
                    "-NoExit".to_owned(),
                    "-Command".to_owned(),
                    format!("& {quoted}"),
                ],
            }
        }
        WindowsTerminal::Cmd => {
            let mut args = vec!["/k".to_owned()];
            args.extend(argv.iter().cloned());
            ShellCommand {
                program: "cmd".to_owned(),
                args,
            }
        }
    }
}

fn macos_terminal(argv: &[String]) -> ShellCommand {
    let command = argv.join(" ");
    let script = format!(
        "tell application \"Terminal\" to do script \"{}\"",
        escape_applescript(&command)
    );
    ShellCommand {
        program: "osascript".to_owned(),
        args: vec!["-e".to_owned(), script],
    }
}

pub(crate) fn escape_applescript(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '\\' => escaped.push_str("\\\\"),
            '"' => escaped.push_str("\\\""),
            '\n' | '\r' => escaped.push(' '),
            _ => escaped.push(ch),
        }
    }
    escaped
}

pub(crate) fn program_name(program: &str) -> String {
    let name = program
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(program)
        .to_ascii_lowercase();
    name.strip_suffix(".exe").unwrap_or(&name).to_owned()
}

fn bare_program(program: &str) -> String {
    let name = program_name(program);
    match name.as_str() {
        "ptyxis" | "kgx" | "gnome-terminal" | "xterm" | "open" | "osascript" | "wt"
        | "powershell" | "pwsh" | "cmd" => name,
        _ => "xterm".to_owned(),
    }
}
