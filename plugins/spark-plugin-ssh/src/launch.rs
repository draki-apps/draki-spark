use spark_plugin_guest::{ActionOutcome, ExecRequest, HostApi};

use crate::parse::is_valid_alias;

const ALLOWED_PROGRAMS: &[&str] = &[
    "ssh",
    "osascript",
    "open",
    "gnome-terminal",
    "xterm",
    "wt",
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
    let launch = connect_command(alias, os, terminal_hint);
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
    if program_name(&program).contains("gnome-terminal") {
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
    if hint_names_gnome(trimmed) {
        "gnome-terminal".to_owned()
    } else {
        "xterm".to_owned()
    }
}

fn windows_launch(alias: &str, hint: &str) -> Launch {
    if hint.to_ascii_lowercase().contains("wt")
        || hint.to_ascii_lowercase().contains("windows terminal")
    {
        launch("wt", ["ssh", alias])
    } else {
        launch("cmd", ["/C", "start", "ssh", alias])
    }
}

fn hint_names_gnome(hint: &str) -> bool {
    hint.to_ascii_lowercase().contains("gnome")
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
    program
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(program)
        .to_ascii_lowercase()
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
    } else if os.contains("windows") {
        OsKind::Windows
    } else {
        OsKind::Linux
    }
}
