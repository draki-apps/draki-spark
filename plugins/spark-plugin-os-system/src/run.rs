use spark_plugin_guest::{ExecRequest, ExecResponse, HostApi};

use super::controls::Control;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Snapshot {
    pub dark: bool,
    pub auto: bool,
    pub wifi_device: Option<String>,
    pub wifi_on: bool,
    pub bluetooth_available: bool,
    pub bluetooth_on: bool,
    pub muted: bool,
    pub output_volume: u8,
    pub mic_muted: bool,
    pub input_volume: Option<u8>,
    pub do_not_disturb: bool,
    pub media_playing: Option<bool>,
    pub dock_autohide: bool,
    pub dock_position: String,
    pub hidden_files: bool,
    pub file_extensions: bool,
    pub desktop_icons: bool,
    pub keep_awake: bool,
}

impl Default for Snapshot {
    fn default() -> Self {
        Self {
            dark: false,
            auto: false,
            wifi_device: None,
            wifi_on: false,
            bluetooth_available: false,
            bluetooth_on: false,
            muted: false,
            output_volume: 50,
            mic_muted: false,
            input_volume: None,
            do_not_disturb: false,
            media_playing: None,
            dock_autohide: false,
            dock_position: "bottom".into(),
            hidden_files: false,
            file_extensions: false,
            desktop_icons: true,
            keep_awake: false,
        }
    }
}

pub(crate) fn snapshot(
    host: &(impl HostApi + ?Sized),
    controls: &[Control],
) -> Result<Snapshot, String> {
    let mut snap = Snapshot::default();
    if controls.contains(&Control::DarkMode) || controls.contains(&Control::Appearance) {
        let style = read(host, "defaults", &["read", "-g", "AppleInterfaceStyle"])?;
        let auto = read(
            host,
            "defaults",
            &["read", "-g", "AppleInterfaceStyleSwitchesAutomatically"],
        )?;
        snap.dark = style.ok && style.stdout.trim().eq_ignore_ascii_case("Dark");
        snap.auto = bool_text(&auto.stdout, auto.ok, false);
    }
    if controls.contains(&Control::Wifi) {
        let ports = read(host, "networksetup", &["-listallhardwareports"])?;
        snap.wifi_device = wifi_device(&ports.stdout);
        if let Some(device) = &snap.wifi_device {
            let power = read(host, "networksetup", &["-getairportpower", device])?;
            snap.wifi_on = power.stdout.to_ascii_lowercase().contains(": on");
        }
    }
    if controls.contains(&Control::Mute)
        || controls.contains(&Control::Volume)
        || controls.contains(&Control::MicMute)
    {
        let volume = read(host, "osascript", &["-e", "get volume settings"])?;
        let (muted, out_vol, in_vol) = parse_macos_volume_settings(&volume.stdout);
        snap.muted = muted;
        snap.output_volume = out_vol;
        snap.input_volume = in_vol;
        snap.mic_muted = in_vol == Some(0);
    }
    if controls.contains(&Control::DockAutoHide) {
        snap.dock_autohide = defaults_bool(host, &["read", "com.apple.dock", "autohide"], false)?;
    }
    if controls.contains(&Control::DockPosition) {
        let pos = read(host, "defaults", &["read", "com.apple.dock", "orientation"])?;
        snap.dock_position =
            super::items::dock_orientation(if pos.ok { &pos.stdout } else { "bottom" }).into();
    }
    if controls.contains(&Control::HiddenFiles) {
        snap.hidden_files = defaults_bool(
            host,
            &["read", "com.apple.finder", "AppleShowAllFiles"],
            false,
        )?;
    }
    if controls.contains(&Control::FileExtensions) {
        snap.file_extensions = defaults_bool(
            host,
            &["read", "NSGlobalDomain", "AppleShowAllExtensions"],
            false,
        )?;
    }
    if controls.contains(&Control::DesktopIcons) {
        snap.desktop_icons =
            defaults_bool(host, &["read", "com.apple.finder", "CreateDesktop"], true)?;
    }
    if controls.contains(&Control::KeepAwake) {
        snap.keep_awake = host.kv_get(KEEP).as_deref() == Some("1");
    }
    super::macos_extra::fill_snapshot(host, controls, &mut snap)?;
    Ok(snap)
}

pub(crate) const KEEP: &str = "keep-awake";

pub(crate) struct Out {
    pub ok: bool,
    pub stdout: String,
}

pub(crate) fn read(
    host: &(impl HostApi + ?Sized),
    program: &str,
    args: &[&str],
) -> Result<Out, String> {
    match host.exec_command(&request(program, args)) {
        Ok(response) => Ok(decode(response)),
        Err(_) => Ok(Out {
            ok: false,
            stdout: String::new(),
        }),
    }
}

pub(crate) fn run(
    host: &(impl HostApi + ?Sized),
    program: &str,
    args: &[&str],
) -> Result<(), String> {
    let response = host.exec_command(&request(program, args))?;
    if response.exit_code == 0 {
        Ok(())
    } else {
        Err(format!("{program} exited {}", response.exit_code))
    }
}

pub(crate) fn run_all(
    host: &(impl HostApi + ?Sized),
    commands: &[(&str, Vec<String>)],
) -> Result<(), String> {
    for (program, args) in commands {
        let refs: Vec<&str> = args.iter().map(String::as_str).collect();
        run(host, program, &refs)?;
    }
    Ok(())
}

pub(crate) fn defaults_bool(
    host: &(impl HostApi + ?Sized),
    args: &[&str],
    missing: bool,
) -> Result<bool, String> {
    let output = read(host, "defaults", args)?;
    Ok(bool_text(&output.stdout, output.ok, missing))
}

pub(crate) fn bool_restart(
    host: &(impl HostApi + ?Sized),
    payload: &str,
    domain: &str,
    key: &str,
    process: &str,
    label: &str,
) -> Result<String, String> {
    let on = on_off(payload)?;
    let value = if on { "true" } else { "false" };
    run_all(
        host,
        &[
            cmd("defaults", &["write", domain, key, "-bool", value]),
            cmd("killall", &[process]),
        ],
    )?;
    let state = if on { "shown" } else { "hidden" };
    Ok(match label {
        "Dock auto-hide" => format!("Dock auto-hide {}", if on { "on" } else { "off" }),
        "Hidden files" => format!("Hidden files {state}"),
        "File extensions" => format!("File extensions {state}"),
        "Desktop icons" => format!("Desktop icons {state}"),
        _ => format!("{label} {}", if on { "on" } else { "off" }),
    })
}

pub(crate) fn appearance(dark: bool) -> Vec<(&'static str, Vec<String>)> {
    let value = if dark { "true" } else { "false" };
    let script = format!(
        "tell application \"System Events\" to tell appearance preferences to set dark mode to {value}"
    );
    vec![
        cmd(
            "defaults",
            &[
                "write",
                "-g",
                "AppleInterfaceStyleSwitchesAutomatically",
                "-bool",
                "false",
            ],
        ),
        cmd("osascript", &["-e", &script]),
    ]
}

pub(crate) fn cmd(program: &'static str, args: &[&str]) -> (&'static str, Vec<String>) {
    (program, args.iter().map(|arg| (*arg).to_owned()).collect())
}

pub(crate) fn request(program: &str, args: &[&str]) -> ExecRequest {
    ExecRequest {
        program: program.into(),
        args: args.iter().map(|arg| (*arg).to_owned()).collect(),
        cwd: None,
        env: Vec::new(),
        stdin: None,
        timeout_ms: Some(2_000),
    }
}

fn decode(response: ExecResponse) -> Out {
    Out {
        ok: response.exit_code == 0,
        stdout: String::from_utf8_lossy(&response.stdout).into_owned(),
    }
}

pub(crate) fn bool_text(stdout: &str, ok: bool, missing: bool) -> bool {
    if !ok {
        return missing;
    }
    match stdout.trim().to_ascii_lowercase().as_str() {
        "1" | "true" | "yes" => true,
        "0" | "false" | "no" => false,
        _ => missing,
    }
}

pub(crate) fn wifi_device(output: &str) -> Option<String> {
    let mut wifi = false;
    for line in output.lines() {
        let line = line.trim();
        if let Some(port) = line.strip_prefix("Hardware Port:") {
            let port = port.trim();
            wifi = port.eq_ignore_ascii_case("Wi-Fi") || port.eq_ignore_ascii_case("AirPort");
        } else if wifi && let Some(device) = line.strip_prefix("Device:") {
            let device = device.trim();
            if !device.is_empty() && device.chars().all(|ch| ch.is_ascii_alphanumeric()) {
                return Some(device.to_owned());
            }
            wifi = false;
        }
    }
    None
}

pub(crate) fn parse_macos_volume_settings(output: &str) -> (bool, u8, Option<u8>) {
    let mut volume = 50_u8;
    let mut muted = false;
    let mut input_volume = None;
    for part in output.split(',') {
        let part = part.trim();
        if let Some(value) = part.strip_prefix("output volume:") {
            if let Ok(parsed) = value.trim().parse::<u8>() {
                volume = parsed.min(100);
            }
        } else if let Some(value) = part.strip_prefix("input volume:") {
            if let Ok(parsed) = value.trim().parse::<u8>() {
                input_volume = Some(parsed.min(100));
            }
        } else if let Some(value) = part.strip_prefix("output muted:") {
            muted = value.trim().eq_ignore_ascii_case("true");
        }
    }
    (muted, volume, input_volume)
}

pub(crate) fn on_off(payload: &str) -> Result<bool, String> {
    match payload {
        "on" => Ok(true),
        "off" => Ok(false),
        other => Err(format!("unsupported toggle `{other}`")),
    }
}
