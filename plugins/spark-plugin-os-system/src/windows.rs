//! Windows system settings snapshot, parsers, and command builders.

use spark_plugin_guest::HostApi;

use super::controls::Control;
use super::run::{KEEP, Snapshot, cmd, on_off, read, request, run, run_all};

const PERSONALIZE_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
const EXPLORER_ADV_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced";

const AUDIO_PRELUDE: &str = "Add-Type -TypeDefinition 'using System;using System.Runtime.InteropServices;[Guid(\"5CDF2C82-841E-4546-9722-0CF74078229A\"),InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]interface IAudioEndpointVolume{int a();int b();int c();int d();int SetMasterVolumeLevelScalar(float f,Guid g);int f();int GetMasterVolumeLevelScalar(out float f);int h();int i();int j();int k();int SetMute([MarshalAs(UnmanagedType.Bool)]bool m,Guid g);int GetMute(out bool m);}[Guid(\"D666063F-1587-4E43-81F1-B948E807363F\"),InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]interface IMMDevice{int Activate(ref Guid id,int c,IntPtr p,[MarshalAs(UnmanagedType.IUnknown)]out object o);}[Guid(\"A95664D2-9614-4F35-A746-DE8DB63617E6\"),InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]interface IMMDeviceEnumerator{int a();int GetDefaultAudioEndpoint(int d,int r,out IMMDevice e);}[ComImport,Guid(\"BCDE0395-E52F-467C-8E3D-C4579291692E\")]class MMDeviceEnumeratorComObject{}public class SparkAudio{static IAudioEndpointVolume V(){var e=(IMMDeviceEnumerator)(new MMDeviceEnumeratorComObject());IMMDevice d;e.GetDefaultAudioEndpoint(0,1,out d);var g=typeof(IAudioEndpointVolume).GUID;object o;d.Activate(ref g,23,IntPtr.Zero,out o);return(IAudioEndpointVolume)o;}public static string Get(){var v=V();float l;bool m;v.GetMasterVolumeLevelScalar(out l);v.GetMute(out m);return(m?\"1\":\"0\")+\":\"+Math.Round(l*100);}public static void Mute(bool m){V().SetMute(m,Guid.Empty);}public static void Set(int p){var v=V();v.SetMute(false,Guid.Empty);v.SetMasterVolumeLevelScalar(p/100f,Guid.Empty);}}';";

const KEEP_AWAKE_SCRIPT: &str = "Add-Type -MemberDefinition '[DllImport(\"kernel32.dll\")]public static extern uint SetThreadExecutionState(uint f);' -Name SparkPwr -Namespace Win32;[Win32.SparkPwr]::SetThreadExecutionState(0x80000003)|Out-Null;while($true){Start-Sleep -Seconds 30;[Win32.SparkPwr]::SetThreadExecutionState(0x80000003)|Out-Null}";

pub(crate) fn snapshot(
    host: &(impl HostApi + ?Sized),
    controls: &[Control],
) -> Result<Snapshot, String> {
    let mut snap = Snapshot::default();
    if controls.contains(&Control::DarkMode) || controls.contains(&Control::Appearance) {
        let out = read(
            host,
            "reg",
            &["query", PERSONALIZE_KEY, "/v", "AppsUseLightTheme"],
        )?;
        if out.ok
            && let Some(val) = parse_reg_dword(&out.stdout, "AppsUseLightTheme")
        {
            snap.dark = val == 0;
        }
    }
    if controls.contains(&Control::Wifi) {
        let out = read(host, "netsh", &["interface", "show", "interface"])?;
        if out.ok
            && let Some((iface, enabled)) = parse_netsh_wifi(&out.stdout)
        {
            snap.wifi_device = Some(iface);
            snap.wifi_on = enabled;
        }
    }
    if controls.contains(&Control::Mute) || controls.contains(&Control::Volume) {
        let script = format!("{AUDIO_PRELUDE}[SparkAudio]::Get()");
        let out = read(
            host,
            "powershell",
            &["-NoProfile", "-NonInteractive", "-Command", &script],
        )?;
        if out.ok
            && let Some((muted, vol)) = parse_windows_audio(&out.stdout)
        {
            snap.muted = muted;
            snap.output_volume = vol;
        }
    }
    if controls.contains(&Control::HiddenFiles) {
        let out = read(host, "reg", &["query", EXPLORER_ADV_KEY, "/v", "Hidden"])?;
        if out.ok
            && let Some(val) = parse_reg_dword(&out.stdout, "Hidden")
        {
            snap.hidden_files = val == 1;
        }
    }
    if controls.contains(&Control::FileExtensions) {
        let out = read(
            host,
            "reg",
            &["query", EXPLORER_ADV_KEY, "/v", "HideFileExt"],
        )?;
        if out.ok
            && let Some(val) = parse_reg_dword(&out.stdout, "HideFileExt")
        {
            snap.file_extensions = val == 0;
        }
    }
    if controls.contains(&Control::DesktopIcons) {
        let out = read(host, "reg", &["query", EXPLORER_ADV_KEY, "/v", "HideIcons"])?;
        if out.ok
            && let Some(val) = parse_reg_dword(&out.stdout, "HideIcons")
        {
            snap.desktop_icons = val == 0;
        }
    }
    if controls.contains(&Control::KeepAwake) {
        snap.keep_awake = host.kv_get(KEEP).as_deref() == Some("1");
    }
    Ok(snap)
}

pub(crate) fn apply(
    host: &(impl HostApi + ?Sized),
    action_id: &str,
    payload: &str,
) -> Result<String, String> {
    match action_id {
        "direct:dark-mode" => {
            let dark = on_off(payload)?;
            run_all(host, &windows_dark_mode_cmds(dark))?;
            Ok(if dark {
                "Dark Mode on"
            } else {
                "Dark Mode off"
            }
            .into())
        }
        "direct:appearance" => match payload {
            "light" => {
                run_all(host, &windows_dark_mode_cmds(false))?;
                Ok("Appearance set to Light".into())
            }
            "dark" => {
                run_all(host, &windows_dark_mode_cmds(true))?;
                Ok("Appearance set to Dark".into())
            }
            other => Err(format!("unsupported appearance `{other}`")),
        },
        "direct:wifi" => {
            let on = on_off(payload)?;
            let out = read(host, "netsh", &["interface", "show", "interface"])?;
            let iface = parse_netsh_wifi(&out.stdout)
                .map(|(name, _)| name)
                .ok_or_else(|| "Wi-Fi device not found".to_owned())?;
            run_all(host, &[windows_wifi_cmd(&iface, on)])?;
            Ok(format!("Wi-Fi {}", if on { "on" } else { "off" }))
        }
        "direct:mute" => {
            let muted = on_off(payload)?;
            run_all(host, &[windows_mute_cmd(muted)])?;
            Ok(if muted {
                "Sound muted"
            } else {
                "Sound unmuted"
            }
            .into())
        }
        "direct:volume" => {
            let command = windows_volume_cmd(payload)?;
            run_all(host, &[command])?;
            Ok(if payload == "mute" {
                "Sound muted".into()
            } else {
                format!("Volume set to {payload}%")
            })
        }
        "direct:finder-hidden-files" => {
            let show = on_off(payload)?;
            run_all(host, &[windows_hidden_files_cmd(show)])?;
            Ok(format!(
                "Hidden files {}",
                if show { "shown" } else { "hidden" }
            ))
        }
        "direct:finder-file-extensions" => {
            let show = on_off(payload)?;
            run_all(host, &[windows_file_extensions_cmd(show)])?;
            Ok(format!(
                "File extensions {}",
                if show { "shown" } else { "hidden" }
            ))
        }
        "direct:finder-desktop-icons" => {
            let show = on_off(payload)?;
            run_all(host, &[windows_desktop_icons_cmd(show)])?;
            Ok(format!(
                "Desktop icons {}",
                if show { "shown" } else { "hidden" }
            ))
        }
        "direct:keep-awake" => {
            let on = on_off(payload)?;
            if on {
                let (program, args) = windows_keep_awake_cmd();
                let refs: Vec<&str> = args.iter().map(String::as_str).collect();
                host.spawn_detached(&request(program, &refs))?;
                host.kv_set(KEEP, "1")?;
                Ok("Keep awake on".into())
            } else {
                let _ = run(
                    host,
                    "powershell",
                    &[
                        "-NoProfile",
                        "-NonInteractive",
                        "-Command",
                        "Get-CimInstance Win32_Process -Filter \"Name='powershell.exe'\" | Where-Object { $_.CommandLine -like '*SparkPwr*' } | ForEach-Object { Stop-Process -Id $_.ProcessId -Force }",
                    ],
                );
                host.kv_set(KEEP, "0")?;
                Ok("Keep awake off".into())
            }
        }
        other => Err(format!("unsupported system action `{other}`")),
    }
}

pub(crate) fn windows_dark_mode_cmds(dark: bool) -> Vec<(&'static str, Vec<String>)> {
    let light_val = if dark { "0" } else { "1" };
    vec![
        reg_dword_cmd(PERSONALIZE_KEY, "AppsUseLightTheme", light_val),
        reg_dword_cmd(PERSONALIZE_KEY, "SystemUsesLightTheme", light_val),
    ]
}

pub(crate) fn windows_wifi_cmd(iface: &str, on: bool) -> (&'static str, Vec<String>) {
    cmd(
        "netsh",
        &[
            "interface",
            "set",
            "interface",
            &format!("name={iface}"),
            if on {
                "admin=enabled"
            } else {
                "admin=disabled"
            },
        ],
    )
}

pub(crate) fn windows_mute_cmd(muted: bool) -> (&'static str, Vec<String>) {
    let arg = if muted { "$true" } else { "$false" };
    let script = format!("{AUDIO_PRELUDE}[SparkAudio]::Mute({arg})");
    cmd(
        "powershell",
        &["-NoProfile", "-NonInteractive", "-Command", &script],
    )
}

pub(crate) fn windows_volume_cmd(payload: &str) -> Result<(&'static str, Vec<String>), String> {
    let script = match payload {
        "mute" => format!("{AUDIO_PRELUDE}[SparkAudio]::Mute($true)"),
        "25" | "50" | "75" | "100" => format!("{AUDIO_PRELUDE}[SparkAudio]::Set({payload})"),
        other => return Err(format!("unsupported volume `{other}`")),
    };
    Ok(cmd(
        "powershell",
        &["-NoProfile", "-NonInteractive", "-Command", &script],
    ))
}

pub(crate) fn windows_hidden_files_cmd(show: bool) -> (&'static str, Vec<String>) {
    reg_dword_cmd(EXPLORER_ADV_KEY, "Hidden", if show { "1" } else { "2" })
}

pub(crate) fn windows_file_extensions_cmd(show: bool) -> (&'static str, Vec<String>) {
    reg_dword_cmd(
        EXPLORER_ADV_KEY,
        "HideFileExt",
        if show { "0" } else { "1" },
    )
}

pub(crate) fn windows_desktop_icons_cmd(show: bool) -> (&'static str, Vec<String>) {
    reg_dword_cmd(EXPLORER_ADV_KEY, "HideIcons", if show { "0" } else { "1" })
}

pub(crate) fn windows_keep_awake_cmd() -> (&'static str, Vec<String>) {
    cmd(
        "powershell",
        &[
            "-NoProfile",
            "-NonInteractive",
            "-WindowStyle",
            "Hidden",
            "-Command",
            KEEP_AWAKE_SCRIPT,
        ],
    )
}

fn reg_dword_cmd(key: &str, value_name: &str, dword: &str) -> (&'static str, Vec<String>) {
    cmd(
        "reg",
        &[
            "add",
            key,
            "/v",
            value_name,
            "/t",
            "REG_DWORD",
            "/d",
            dword,
            "/f",
        ],
    )
}

pub(crate) fn parse_reg_dword(stdout: &str, value_name: &str) -> Option<u32> {
    for line in stdout.lines() {
        let trimmed = line.trim();
        let mut parts = trimmed.split_whitespace();
        let Some(name) = parts.next() else {
            continue;
        };
        if !name.eq_ignore_ascii_case(value_name) {
            continue;
        }
        let _reg_type = parts.next()?;
        let raw = parts.next()?;
        if let Some(hex) = raw.strip_prefix("0x").or_else(|| raw.strip_prefix("0X")) {
            return u32::from_str_radix(hex, 16).ok();
        }
        return raw.parse::<u32>().ok();
    }
    None
}

pub(crate) fn parse_netsh_wifi(stdout: &str) -> Option<(String, bool)> {
    for line in stdout.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with("Admin") || trimmed.starts_with('-') {
            continue;
        }
        let tokens: Vec<&str> = trimmed.split_whitespace().collect();
        if tokens.len() < 4 {
            continue;
        }
        let admin = tokens[0];
        let name = tokens[3..].join(" ");
        let lower = name.to_ascii_lowercase();
        if lower == "wi-fi" || lower == "wifi" || lower == "wlan" || lower.starts_with("wi-fi ") {
            let enabled = admin.eq_ignore_ascii_case("enabled");
            return Some((name, enabled));
        }
    }
    None
}

pub(crate) fn parse_windows_audio(stdout: &str) -> Option<(bool, u8)> {
    let line = stdout.lines().rev().find(|l| l.contains(':'))?.trim();
    let (mute_part, vol_part) = line.split_once(':')?;
    let muted = mute_part.trim() == "1" || mute_part.trim().eq_ignore_ascii_case("true");
    let vol: u8 = vol_part.trim().parse::<u16>().ok()?.min(100) as u8;
    Some((muted, vol))
}
