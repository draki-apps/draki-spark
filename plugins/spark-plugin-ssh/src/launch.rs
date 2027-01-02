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
    let parsed_os = parse_os(os);
    let resolved_hint = match known_terminal_from_hint(parsed_os, terminal_hint) {
        Some(known) if program_available(host, parsed_os, known) => known.to_owned(),
        _ => probe_terminal_hint(host, os),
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

fn known_terminal_from_hint(os: OsKind, hint: &str) -> Option<&'static str> {
    let trimmed = hint.trim();
    if trimmed.is_empty() {
        return None;
    }
    let name = program_name(trimmed);
    let lower = trimmed.to_ascii_lowercase();
    match os {
        OsKind::Macos => {
            if lower.contains("ghostty") {
                Some("ghostty")
            } else if lower.contains("iterm") {
                Some("iterm")
            } else if lower.contains("terminal") || trimmed.contains("终端") {
                Some("terminal")
            } else {
                None
            }
        }
        OsKind::Linux => {
            if name == "ptyxis" || lower.contains("ptyxis") {
                Some("ptyxis")
            } else if name == "kgx"
                || lower.contains("kgx")
                || lower.contains("org.gnome.console")
                || lower.contains("gnome console")
                || lower == "console"
            {
                Some("kgx")
            } else if name == "gnome-terminal"
                || lower.contains("gnome-terminal")
                || lower.contains("gnome terminal")
                || lower.contains("org.gnome.terminal")
            {
                Some("gnome-terminal")
            } else if name == "xterm" || lower.contains("xterm") {
                Some("xterm")
            } else {
                None
            }
        }
        OsKind::Windows => {
            if name == "wt"
                || name == "windowsterminal"
                || lower.contains("wt.exe")
                || lower.contains("windowsterminal")
                || lower.contains("windows terminal")
            {
                Some("wt")
            } else if name == "pwsh" || lower.contains("pwsh") {
                Some("pwsh")
            } else if name == "powershell" || lower.contains("powershell") {
                Some("powershell")
            } else if name == "cmd" || lower.contains("cmd.exe") {
                Some("cmd")
            } else {
                None
            }
        }
    }
}

fn program_available(host: &impl HostApi, os: OsKind, program: &str) -> bool {
    match os {
        OsKind::Macos => true,
        OsKind::Linux => linux_program_available(host, program),
        OsKind::Windows => windows_program_available(host, program),
    }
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
    match known_terminal_from_hint(OsKind::Macos, hint) {
        Some("ghostty") => launch("open", ["-na", "Ghostty", "--args", "-e", "ssh", alias]),
        Some("iterm") => launch("osascript", ["-e", &iterm_script(alias)]),
        _ => launch("osascript", ["-e", &terminal_script(alias)]),
    }
}

fn linux_launch(alias: &str, hint: &str) -> Launch {
    let program = known_terminal_from_hint(OsKind::Linux, hint).unwrap_or("xterm");
    if matches!(program, "gnome-terminal" | "kgx" | "ptyxis") {
        launch(program, ["--", "ssh", "--", alias])
    } else {
        launch(program, ["-e", "ssh", "--", alias])
    }
}

fn windows_launch(alias: &str, hint: &str) -> Launch {
    match known_terminal_from_hint(OsKind::Windows, hint) {
        Some("wt") => launch("wt", ["-w", "0", "new-tab", "--", "ssh", "--", alias]),
        Some("pwsh") => launch("pwsh", ["-NoExit", "-Command", &powershell_ssh_cmd(alias)]),
        Some("powershell") => launch(
            "powershell",
            ["-NoExit", "-Command", &powershell_ssh_cmd(alias)],
        ),
        _ => launch("cmd", ["/C", "start", "", "ssh", "--", alias]),
    }
}

fn powershell_ssh_cmd(alias: &str) -> String {
    let quoted = alias.replace('\'', "''");
    format!("& 'ssh' '{quoted}'")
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
