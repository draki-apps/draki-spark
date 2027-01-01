use spark_plugin_guest::{ActionOutcome, ExecRequest, HostApi};

use crate::parse::is_valid_alias;

const ALLOWED_PROGRAMS: &[&str] = &[
    "ssh",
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Launch {
    pub program: String,
    pub args: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OsKind {
    Macos,
    Linux,
    Windows,
}

pub(crate) fn connecting_outcome(alias: &str) -> ActionOutcome {
    ActionOutcome {
        close_launcher: true,
        toast: Some(format!("Connecting to {alias}…")),
        copy_text: None,
        open_url: None,
        replace_query: None,
        refresh_results: false,
    }
}

pub(crate) fn connect(
    host: &impl HostApi,
    alias: &str,
    os: &str,
    terminal_hint: &str,
) -> Result<ActionOutcome, String> {
    if !is_valid_alias(alias) {
        return Err("invalid ssh alias".to_owned());
    }
    let resolved_hint = if terminal_hint.trim().is_empty() {
        probe_terminal_hint(host, os)
    } else {
        terminal_hint.to_owned()
    };
    let launch = connect_command(alias, os, &resolved_hint);
    if !allowed_program(&launch.program) {
        return Err("ssh terminal program is not allowed".to_owned());
    }
    host.spawn_detached(&ExecRequest {
        program: launch.program,
        args: launch.args,
        cwd: None,
        env: Vec::new(),
        stdin: None,
        timeout_ms: None,
    })?;
    Ok(connecting_outcome(alias))
}

fn probe_terminal_hint(host: &impl HostApi, os: &str) -> String {
    match parse_os(os) {
        OsKind::Macos => String::new(),
        OsKind::Linux => {
            for candidate in ["ptyxis", "kgx", "gnome-terminal"] {
                if linux_program_available(host, candidate) {
                    return candidate.to_owned();
                }
            }
            String::new()
        }
        OsKind::Windows => {
            for candidate in ["wt", "pwsh", "powershell"] {
                if windows_program_available(host, candidate) {
                    return candidate.to_owned();
                }
            }
            String::new()
        }
    }
}

fn linux_program_available(host: &impl HostApi, program: &str) -> bool {
    host.exec_command(&ExecRequest {
        program: program.to_owned(),
        args: vec!["--version".to_owned()],
        cwd: None,
        env: Vec::new(),
        stdin: None,
        timeout_ms: Some(2_000),
    })
    .is_ok_and(|res| res.exit_code == 0)
}

fn windows_program_available(host: &impl HostApi, program: &str) -> bool {
    host.exec_command(&ExecRequest {
        program: "cmd".to_owned(),
        args: vec!["/C".to_owned(), "where".to_owned(), program.to_owned()],
        cwd: None,
        env: Vec::new(),
        stdin: None,
        timeout_ms: Some(2_000),
    })
    .is_ok_and(|res| res.exit_code == 0)
}

pub(crate) fn connect_command(alias: &str, os: &str, terminal_hint: &str) -> Launch {
    match parse_os(os) {
        OsKind::Macos => macos_launch(alias, terminal_hint),
        OsKind::Linux => linux_launch(alias, terminal_hint),
        OsKind::Windows => windows_launch(alias, terminal_hint),
    }
}

fn macos_launch(alias: &str, hint: &str) -> Launch {
    let hint = hint.to_ascii_lowercase();
    if hint.contains("ghostty") {
        launch("open", ["-na", "Ghostty", "--args", "-e", "ssh", alias])
    } else if hint.contains("iterm") {
        launch("osascript", ["-e", &iterm_script(alias)])
    } else {
        launch("osascript", ["-e", &terminal_script(alias)])
    }
}

fn linux_launch(alias: &str, hint: &str) -> Launch {
    let program = linux_program(hint);
    if matches!(
        program_name(&program).as_str(),
        "gnome-terminal" | "kgx" | "ptyxis"
    ) {
        launch(&program, ["--", "ssh", alias])
    } else {
        launch(&program, ["-e", "ssh", alias])
    }
}

fn linux_program(hint: &str) -> String {
    let trimmed = hint.trim();
    if is_direct_program(trimmed) && allowed_program(trimmed) {
        return program_name(trimmed);
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.contains("ptyxis") {
        "ptyxis".to_owned()
    } else if lower.contains("kgx") || lower.contains("console") {
        "kgx".to_owned()
    } else if lower.contains("gnome") {
        "gnome-terminal".to_owned()
    } else {
        "xterm".to_owned()
    }
}

fn windows_launch(alias: &str, hint: &str) -> Launch {
    let lower = program_name(hint);
    let full = hint.trim().to_ascii_lowercase();
    if lower == "wt" || full.contains("wt.exe") || full.contains("windows terminal") {
        launch("wt", ["ssh", alias])
    } else if lower == "pwsh" || full.contains("pwsh") {
        launch("pwsh", ["-NoExit", "-Command", &powershell_ssh_cmd(alias)])
    } else if lower == "powershell" || full.contains("powershell") {
        launch(
            "powershell",
            ["-NoExit", "-Command", &powershell_ssh_cmd(alias)],
        )
    } else {
        launch("cmd", ["/C", "start", "ssh", alias])
    }
}

fn powershell_ssh_cmd(alias: &str) -> String {
    let quoted = alias.replace('\'', "''");
    format!("& 'ssh' '{quoted}'")
}

fn is_direct_program(program: &str) -> bool {
    !program.is_empty()
        && !program.chars().any(char::is_whitespace)
        && !program.contains('\n')
        && !program.contains('\0')
        && !is_shell_program(program)
}

fn is_shell_program(program: &str) -> bool {
    matches!(
        program_name(program).as_str(),
        "sh" | "bash" | "zsh" | "fish" | "cmd" | "powershell" | "pwsh" | "command"
    )
}

fn program_name(program: &str) -> String {
    let name = program
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(program)
        .to_ascii_lowercase();
    name.strip_suffix(".exe").unwrap_or(&name).to_owned()
}

fn allowed_program(program: &str) -> bool {
    ALLOWED_PROGRAMS.contains(&program_name(program).as_str())
}

fn terminal_script(alias: &str) -> String {
    let command = applescript_string(&format!("ssh {alias}"));
    format!("tell application \"Terminal\"\nactivate\ndo script \"{command}\"\nend tell")
}

fn iterm_script(alias: &str) -> String {
    let command = applescript_string(&format!("ssh {alias}"));
    format!(
        "tell application \"iTerm\"\nactivate\ncreate window with default profile command \"{command}\"\nend tell"
    )
}

pub(crate) fn applescript_string(value: &str) -> String {
    value.replace('\\', "\\\\").replace('"', "\\\"")
}

fn launch(program: &str, args: impl IntoIterator<Item = impl Into<String>>) -> Launch {
    Launch {
        program: program.to_owned(),
        args: args.into_iter().map(Into::into).collect(),
    }
}

fn parse_os(os: &str) -> OsKind {
    let os = os.trim().to_ascii_lowercase();
    if os.contains("mac") || os == "darwin" {
        OsKind::Macos
    } else if os.contains("windows") || os == "win32" {
        OsKind::Windows
    } else {
        OsKind::Linux
    }
}
