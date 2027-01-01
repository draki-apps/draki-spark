//! Platform argv tables and detached process spawn.

use std::process::{Command, Stdio};

pub(super) fn command_argv(id: &str) -> Option<&'static [&'static str]> {
    if cfg!(target_os = "macos") {
        macos_argv(id)
    } else {
        linux_argv(id)
    }
}

pub(super) fn macos_argv(id: &str) -> Option<&'static [&'static str]> {
    let argv: &[&str] = match id {
        "sleep" => &["pmset", "sleepnow"],
        "sleepdisplays" => &["pmset", "displaysleepnow"],
        "lock" => &[
            "osascript",
            "-e",
            "tell application \"System Events\" to keystroke \"q\" using {control down, command down}",
        ],
        "emptytrash" => &[
            "osascript",
            "-e",
            "tell application \"Finder\" to empty trash",
        ],
        "restart" => &[
            "osascript",
            "-e",
            "tell application \"System Events\" to restart",
        ],
        "shutdown" => &[
            "osascript",
            "-e",
            "tell application \"System Events\" to shut down",
        ],
        "settings" => &["open", "x-apple.systempreferences:"],
        "theme" => &[
            "osascript",
            "-e",
            "tell application \"System Events\" to tell appearance preferences to set dark mode to not dark mode",
        ],
        _ => return None,
    };
    Some(argv)
}

pub(super) fn linux_argv(id: &str) -> Option<&'static [&'static str]> {
    let argv: &[&str] = match id {
        "lock" => &["xdg-screensaver", "lock"],
        "sleep" => &["systemctl", "suspend"],
        "sleepdisplays" => &["xset", "dpms", "force", "off"],
        "emptytrash" => &["gio", "trash", "--empty"],
        "restart" => &["systemctl", "reboot"],
        "shutdown" => &["systemctl", "poweroff"],
        "settings" => &["xdg-open", "settings://"],
        "theme" => &[
            "gsettings",
            "set",
            "org.gnome.desktop.interface",
            "color-scheme",
            "prefer-dark",
        ],
        _ => return None,
    };
    Some(argv)
}

pub(super) fn success_message(id: &str) -> &'static str {
    match id {
        "lock" => "Locking screen",
        "sleep" => "Sleeping",
        "sleepdisplays" => "Sleeping displays",
        "emptytrash" => "Emptying trash",
        "restart" => "Restarting",
        "shutdown" => "Shutting down",
        "settings" => "Opening system settings",
        "theme" => "Toggling theme",
        _ => "Done",
    }
}

pub(super) fn spawn_detached(argv: &[&str]) -> anyhow::Result<()> {
    let Some((program, args)) = argv.split_first() else {
        return Err(anyhow::anyhow!("system command is missing a program"));
    };
    let mut command = Command::new(program);
    command
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        let _ = command.process_group(0);
    }
    let mut child = command
        .spawn()
        .map_err(|err| anyhow::anyhow!("failed to spawn {program}: {err}"))?;
    match std::thread::Builder::new()
        .name("spark-system".to_string())
        .spawn(move || {
            let _ = child.wait();
        }) {
        Ok(_) => Ok(()),
        Err(err) => Err(anyhow::anyhow!("failed to detach system command: {err}")),
    }
}
