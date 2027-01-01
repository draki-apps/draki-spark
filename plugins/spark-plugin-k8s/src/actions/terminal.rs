//! Terminal openers. Programs are bare allowlisted names; argv is passed as separate args.

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ShellCommand {
    pub program: String,
    pub args: Vec<String>,
}

pub(crate) fn terminal_launch(os: &str, argv: &[String]) -> ShellCommand {
    // Guest context does not expose TERMINAL or a PATH probe. Prefer the
    // allowlisted desktop terminal and let spawn fail closed if it is absent.
    terminal_shell_command(normalize_os(os), None, true, true, argv)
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
        HostOs::Windows => windows_with(has_windows_terminal, argv),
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
    let flag = if program_name(&program) == "gnome-terminal" {
        "--"
    } else {
        "-e"
    };
    let mut args = vec![flag.to_owned()];
    args.extend(argv.iter().cloned());
    ShellCommand { program, args }
}

fn windows_with(has_windows_terminal: bool, argv: &[String]) -> ShellCommand {
    if has_windows_terminal {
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
    } else {
        let mut args = vec!["/k".to_owned()];
        args.extend(argv.iter().cloned());
        ShellCommand {
            program: "cmd".to_owned(),
            args,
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
        "gnome-terminal" | "xterm" | "open" | "osascript" | "wt" | "cmd" => name,
        _ => "xterm".to_owned(),
    }
}
