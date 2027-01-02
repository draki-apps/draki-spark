//! Cross-OS direct-`argv` execution plans (zero shell interpolation) and actionable error messages.

use std::time::Duration;

use super::exec::{
    DEFAULT_COMMAND_TIMEOUT, ExecError, run_argv_bounded, spawn_supervised_fallbacks,
};

const WIN_SLEEP_PS: &str = "Add-Type -AssemblyName System.Windows.Forms; \
[System.Windows.Forms.Application]::SetSuspendState([System.Windows.Forms.PowerState]::Suspend, $false, $false)";

const WIN_SLEEP_DISPLAYS_PS: &str = "(Add-Type -MemberDefinition \
'[DllImport(\"user32.dll\")] public static extern int PostMessage(int h, int m, int w, int l);' \
-Name U -PassThru)::PostMessage(0xffff, 0x0112, 0xf170, 2)";

const WIN_THEME_TOGGLE_PS: &str = "$p = 'HKCU:\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize'; \
$cur = (Get-ItemProperty -Path $p -Name AppsUseLightTheme -ErrorAction SilentlyContinue).AppsUseLightTheme; \
$next = if ($cur -eq 0) { 1 } else { 0 }; \
Set-ItemProperty -Path $p -Name AppsUseLightTheme -Value $next -Type DWord; \
Set-ItemProperty -Path $p -Name SystemUsesLightTheme -Value $next -Type DWord";

pub(super) const LINUX_GDBUS_LOCK_ARGV: &[&str] = &[
    "gdbus",
    "call",
    "--session",
    "--dest",
    "org.gnome.ScreenSaver",
    "--object-path",
    "/org/gnome/ScreenSaver",
    "--method",
    "org.gnome.ScreenSaver.Lock",
];
pub(super) const LINUX_LOGINCTL_LOCK_ARGV: &[&str] = &["loginctl", "lock-session"];
pub(super) const LINUX_XDG_LOCK_ARGV: &[&str] = &["xdg-screensaver", "lock"];
pub(super) const LINUX_GDBUS_DISPLAY_OFF_ARGV: &[&str] = &[
    "gdbus",
    "call",
    "--session",
    "--dest",
    "org.gnome.Mutter.DisplayConfig",
    "--object-path",
    "/org/gnome/Mutter/DisplayConfig",
    "--method",
    "org.freedesktop.DBus.Properties.Set",
    "org.gnome.Mutter.DisplayConfig",
    "PowerSaveMode",
    "<int32 1>",
];
pub(super) const LINUX_XSET_DISPLAY_OFF_ARGV: &[&str] = &["xset", "dpms", "force", "off"];
pub(super) const LINUX_GSETTINGS_GET_THEME_ARGV: &[&str] = &[
    "gsettings",
    "get",
    "org.gnome.desktop.interface",
    "color-scheme",
];
pub(super) const LINUX_GSETTINGS_SET_DARK_ARGV: &[&str] = &[
    "gsettings",
    "set",
    "org.gnome.desktop.interface",
    "color-scheme",
    "prefer-dark",
];
pub(super) const LINUX_GSETTINGS_SET_DEFAULT_ARGV: &[&str] = &[
    "gsettings",
    "set",
    "org.gnome.desktop.interface",
    "color-scheme",
    "default",
];

#[derive(Debug, Clone, Copy)]
pub(super) enum SystemExecPlan {
    CliFallbacks {
        candidates: &'static [&'static [&'static str]],
        remediation: &'static str,
    },
    GuiLauncher {
        candidates: &'static [&'static [&'static str]],
        remediation: &'static str,
    },
    LinuxThemeToggle {
        remediation: &'static str,
    },
}

impl SystemExecPlan {
    #[cfg(test)]
    pub(super) fn primary_argv(&self) -> &'static [&'static str] {
        match self {
            Self::CliFallbacks { candidates, .. } | Self::GuiLauncher { candidates, .. } => {
                candidates.first().copied().unwrap_or(&[])
            }
            Self::LinuxThemeToggle { .. } => LINUX_GSETTINGS_GET_THEME_ARGV,
        }
    }

    #[cfg(test)]
    pub(super) fn all_argvs(&self) -> Vec<&'static [&'static str]> {
        match self {
            Self::CliFallbacks { candidates, .. } | Self::GuiLauncher { candidates, .. } => {
                candidates.to_vec()
            }
            Self::LinuxThemeToggle { .. } => vec![
                LINUX_GSETTINGS_GET_THEME_ARGV,
                LINUX_GSETTINGS_SET_DARK_ARGV,
                LINUX_GSETTINGS_SET_DEFAULT_ARGV,
            ],
        }
    }

    pub(super) fn remediation(&self) -> &'static str {
        match self {
            Self::CliFallbacks { remediation, .. }
            | Self::GuiLauncher { remediation, .. }
            | Self::LinuxThemeToggle { remediation } => remediation,
        }
    }
}

pub(super) fn host_plan(id: &str) -> Option<SystemExecPlan> {
    if cfg!(target_os = "macos") {
        macos_plan(id)
    } else if cfg!(target_os = "windows") {
        windows_plan(id)
    } else {
        linux_plan(id)
    }
}

#[cfg(test)]
pub(super) fn command_argv(id: &str) -> Option<&'static [&'static str]> {
    host_plan(id).map(|p| p.primary_argv())
}

#[cfg(test)]
pub(super) fn macos_argv(id: &str) -> Option<&'static [&'static str]> {
    macos_plan(id).map(|p| p.primary_argv())
}

#[cfg(test)]
pub(super) fn windows_argv(id: &str) -> Option<&'static [&'static str]> {
    windows_plan(id).map(|p| p.primary_argv())
}

#[cfg(test)]
pub(super) fn linux_argv(id: &str) -> Option<&'static [&'static str]> {
    linux_plan(id).map(|p| p.primary_argv())
}

pub(super) fn macos_plan(id: &str) -> Option<SystemExecPlan> {
    const SLEEP: &[&[&str]] = &[&["pmset", "sleepnow"]];
    const SLEEP_DISP: &[&[&str]] = &[&["pmset", "displaysleepnow"]];
    const LOCK: &[&[&str]] = &[&[
        "osascript",
        "-e",
        "tell application \"System Events\" to keystroke \"q\" using {control down, command down}",
    ]];
    const TRASH: &[&[&str]] = &[&[
        "osascript",
        "-e",
        "tell application \"Finder\" to empty trash",
    ]];
    const RESTART: &[&[&str]] = &[&[
        "osascript",
        "-e",
        "tell application \"System Events\" to restart",
    ]];
    const SHUTDOWN: &[&[&str]] = &[&[
        "osascript",
        "-e",
        "tell application \"System Events\" to shut down",
    ]];
    const SETTINGS: &[&[&str]] = &[&["open", "x-apple.systempreferences:"]];
    const THEME: &[&[&str]] = &[&[
        "osascript",
        "-e",
        "tell application \"System Events\" to tell appearance preferences to set dark mode to not dark mode",
    ]];
    let (candidates, remediation): (&'static [&'static [&'static str]], &'static str) = match id {
        "sleep" | "sleepdisplays" => (
            if id == "sleep" { SLEEP } else { SLEEP_DISP },
            "Ensure macOS `/usr/bin/pmset` is available.",
        ),
        "lock" | "theme" => (
            if id == "lock" { LOCK } else { THEME },
            "Ensure `/usr/bin/osascript` and Automation permission for System Events are enabled.",
        ),
        "emptytrash" => (
            TRASH,
            "Ensure `/usr/bin/osascript` and Automation permission for Finder are enabled.",
        ),
        "restart" | "shutdown" => (
            if id == "restart" { RESTART } else { SHUTDOWN },
            "Ensure macOS `/usr/bin/osascript` is available.",
        ),
        "settings" => (SETTINGS, "Ensure macOS `/usr/bin/open` is available."),
        _ => return None,
    };
    Some(SystemExecPlan::CliFallbacks {
        candidates,
        remediation,
    })
}

pub(super) fn windows_plan(id: &str) -> Option<SystemExecPlan> {
    const LOCK: &[&[&str]] = &[&["rundll32.exe", "user32.dll,LockWorkStation"]];
    const SLEEP: &[&[&str]] = &[&[
        "powershell.exe",
        "-NoProfile",
        "-NonInteractive",
        "-WindowStyle",
        "Hidden",
        "-Command",
        WIN_SLEEP_PS,
    ]];
    const SLEEP_DISP: &[&[&str]] = &[&[
        "powershell.exe",
        "-NoProfile",
        "-NonInteractive",
        "-WindowStyle",
        "Hidden",
        "-Command",
        WIN_SLEEP_DISPLAYS_PS,
    ]];
    const TRASH: &[&[&str]] = &[&[
        "powershell.exe",
        "-NoProfile",
        "-NonInteractive",
        "-WindowStyle",
        "Hidden",
        "-Command",
        "Clear-RecycleBin -Force -ErrorAction SilentlyContinue",
    ]];
    const RESTART: &[&[&str]] = &[&["shutdown", "/r", "/t", "0"]];
    const SHUTDOWN: &[&[&str]] = &[&["shutdown", "/s", "/t", "0"]];
    const SETTINGS: &[&[&str]] = &[&["explorer.exe", "ms-settings:"]];
    const THEME: &[&[&str]] = &[&[
        "powershell.exe",
        "-NoProfile",
        "-NonInteractive",
        "-WindowStyle",
        "Hidden",
        "-Command",
        WIN_THEME_TOGGLE_PS,
    ]];
    if id == "settings" {
        return Some(SystemExecPlan::GuiLauncher {
            candidates: SETTINGS,
            remediation: "Ensure Windows `explorer.exe` is available in System32.",
        });
    }
    let (candidates, remediation): (&'static [&'static [&'static str]], &'static str) = match id {
        "lock" => (
            LOCK,
            "Ensure Windows `rundll32.exe` is available in System32.",
        ),
        "sleep" => (
            SLEEP,
            "Ensure Windows `powershell.exe` is available in PATH.",
        ),
        "sleepdisplays" => (
            SLEEP_DISP,
            "Ensure Windows `powershell.exe` is available in PATH.",
        ),
        "emptytrash" => (
            TRASH,
            "Ensure Windows `powershell.exe` (`Clear-RecycleBin`) is available in PATH.",
        ),
        "restart" => (
            RESTART,
            "Ensure Windows `shutdown.exe` is available in System32.",
        ),
        "shutdown" => (
            SHUTDOWN,
            "Ensure Windows `shutdown.exe` is available in System32.",
        ),
        "theme" => (
            THEME,
            "Ensure Windows `powershell.exe` is available in PATH.",
        ),
        _ => return None,
    };
    Some(SystemExecPlan::CliFallbacks {
        candidates,
        remediation,
    })
}

pub(super) fn linux_plan(id: &str) -> Option<SystemExecPlan> {
    const LOCK: &[&[&str]] = &[
        LINUX_GDBUS_LOCK_ARGV,
        LINUX_LOGINCTL_LOCK_ARGV,
        LINUX_XDG_LOCK_ARGV,
    ];
    const SLEEP: &[&[&str]] = &[&["systemctl", "suspend"]];
    const SLEEP_DISP: &[&[&str]] = &[LINUX_GDBUS_DISPLAY_OFF_ARGV, LINUX_XSET_DISPLAY_OFF_ARGV];
    const TRASH: &[&[&str]] = &[&["gio", "trash", "--empty"]];
    const RESTART: &[&[&str]] = &[&["systemctl", "reboot"]];
    const SHUTDOWN: &[&[&str]] = &[&["systemctl", "poweroff"]];
    const SETTINGS: &[&[&str]] = &[
        &["gnome-control-center"],
        &["systemsettings"],
        &["xfce4-settings-manager"],
    ];
    match id {
        "settings" => Some(SystemExecPlan::GuiLauncher {
            candidates: SETTINGS,
            remediation: "Install `gnome-control-center`, KDE `systemsettings`, or `xfce4-settings-manager`.",
        }),
        "theme" => Some(SystemExecPlan::LinuxThemeToggle {
            remediation: "Install `glib2` (`gsettings`) with the `org.gnome.desktop.interface` schema.",
        }),
        "lock" => Some(SystemExecPlan::CliFallbacks {
            candidates: LOCK,
            remediation: "Install `glib2` (`gdbus`), `systemd` (`loginctl`), or `xdg-utils` (`xdg-screensaver`).",
        }),
        "sleepdisplays" => Some(SystemExecPlan::CliFallbacks {
            candidates: SLEEP_DISP,
            remediation: "Install `glib2` (`gdbus` for GNOME Mutter) or `x11-xserver-utils` (`xset` for X11).",
        }),
        "emptytrash" => Some(SystemExecPlan::CliFallbacks {
            candidates: TRASH,
            remediation: "Install `glib2` / `gvfs` so `gio trash --empty` is available in PATH.",
        }),
        "sleep" | "restart" | "shutdown" => Some(SystemExecPlan::CliFallbacks {
            candidates: match id {
                "sleep" => SLEEP,
                "restart" => RESTART,
                _ => SHUTDOWN,
            },
            remediation: "Ensure `systemctl` (systemd) is installed and available in PATH.",
        }),
        _ => None,
    }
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

pub(super) fn format_actionable_error(id: &str, plan: &SystemExecPlan, err: &ExecError) -> String {
    format!(
        "Cannot run system command `{id}`: {err}. {}",
        plan.remediation()
    )
}

pub(super) fn execute_plan(id: &str, plan: SystemExecPlan) -> anyhow::Result<()> {
    match plan {
        SystemExecPlan::CliFallbacks { candidates, .. } => {
            spawn_supervised_fallbacks(candidates, DEFAULT_COMMAND_TIMEOUT, false)
                .map_err(|err| anyhow::anyhow!(format_actionable_error(id, &plan, &err)))
        }
        SystemExecPlan::GuiLauncher { candidates, .. } => {
            spawn_supervised_fallbacks(candidates, DEFAULT_COMMAND_TIMEOUT, true)
                .map_err(|err| anyhow::anyhow!(format_actionable_error(id, &plan, &err)))
        }
        SystemExecPlan::LinuxThemeToggle { .. } => {
            execute_linux_theme_toggle(DEFAULT_COMMAND_TIMEOUT, &[])
                .map_err(|err| anyhow::anyhow!(format_actionable_error(id, &plan, &err)))
        }
    }
}

pub(super) fn execute_linux_theme_toggle(
    timeout: Duration,
    envs: &[(&str, &str)],
) -> Result<(), ExecError> {
    let current = run_argv_bounded(LINUX_GSETTINGS_GET_THEME_ARGV, timeout, envs)?;
    let is_dark = current
        .stdout
        .trim()
        .trim_matches('\'')
        .eq_ignore_ascii_case("prefer-dark");
    let set_argv = if is_dark {
        LINUX_GSETTINGS_SET_DEFAULT_ARGV
    } else {
        LINUX_GSETTINGS_SET_DARK_ARGV
    };
    let _ = run_argv_bounded(set_argv, timeout, envs)?;
    Ok(())
}
