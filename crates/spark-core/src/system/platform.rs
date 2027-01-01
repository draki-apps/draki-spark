//! Platform argv tables and detached process spawn.

use std::process::{Command, Stdio};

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

const GNOME_LOCK_SH: &str = "gdbus call --session --dest org.gnome.ScreenSaver \
--object-path /org/gnome/ScreenSaver --method org.gnome.ScreenSaver.Lock >/dev/null 2>&1 \
|| loginctl lock-session || xdg-screensaver lock";

const GNOME_SLEEP_DISPLAYS_SH: &str = "gdbus call --session --dest org.gnome.Mutter.DisplayConfig \
--object-path /org/gnome/Mutter/DisplayConfig --method org.freedesktop.DBus.Properties.Set \
org.gnome.Mutter.DisplayConfig PowerSaveMode \"<int32 1>\" >/dev/null 2>&1 \
|| xset dpms force off";

const GNOME_THEME_TOGGLE_SH: &str = "if [ \"$(gsettings get org.gnome.desktop.interface color-scheme 2>/dev/null)\" = \"'prefer-dark'\" ]; \
then gsettings set org.gnome.desktop.interface color-scheme default; \
else gsettings set org.gnome.desktop.interface color-scheme prefer-dark; fi";

pub(super) fn command_argv(id: &str) -> Option<&'static [&'static str]> {
    if cfg!(target_os = "macos") {
        macos_argv(id)
    } else if cfg!(target_os = "windows") {
        windows_argv(id)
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

pub(super) fn windows_argv(id: &str) -> Option<&'static [&'static str]> {
    let argv: &[&str] = match id {
        "lock" => &["rundll32.exe", "user32.dll,LockWorkStation"],
        "sleep" => &[
            "powershell.exe",
            "-NoProfile",
            "-NonInteractive",
            "-WindowStyle",
            "Hidden",
            "-Command",
            WIN_SLEEP_PS,
        ],
        "sleepdisplays" => &[
            "powershell.exe",
            "-NoProfile",
            "-NonInteractive",
            "-WindowStyle",
            "Hidden",
            "-Command",
            WIN_SLEEP_DISPLAYS_PS,
        ],
        "emptytrash" => &[
            "powershell.exe",
            "-NoProfile",
            "-NonInteractive",
            "-WindowStyle",
            "Hidden",
            "-Command",
            "Clear-RecycleBin -Force -ErrorAction SilentlyContinue",
        ],
        "restart" => &["shutdown", "/r", "/t", "0"],
        "shutdown" => &["shutdown", "/s", "/t", "0"],
        "settings" => &["explorer.exe", "ms-settings:"],
        "theme" => &[
            "powershell.exe",
            "-NoProfile",
            "-NonInteractive",
            "-WindowStyle",
            "Hidden",
            "-Command",
            WIN_THEME_TOGGLE_PS,
        ],
        _ => return None,
    };
    Some(argv)
}

pub(super) fn linux_argv(id: &str) -> Option<&'static [&'static str]> {
    let argv: &[&str] = match id {
        "lock" => &["sh", "-c", GNOME_LOCK_SH],
        "sleep" => &["systemctl", "suspend"],
        "sleepdisplays" => &["sh", "-c", GNOME_SLEEP_DISPLAYS_SH],
        "emptytrash" => &["gio", "trash", "--empty"],
        "restart" => &["systemctl", "reboot"],
        "shutdown" => &["systemctl", "poweroff"],
        "settings" => &["gnome-control-center"],
        "theme" => &["sh", "-c", GNOME_THEME_TOGGLE_SH],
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
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let _ = command.creation_flags(CREATE_NO_WINDOW);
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
