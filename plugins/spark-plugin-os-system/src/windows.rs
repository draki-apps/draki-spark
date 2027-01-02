//! Windows system settings snapshot, parsers, and command builders.

use spark_plugin_guest::HostApi;

use super::controls::Control;
use super::run::{KEEP, Snapshot, cmd, on_off, read, request, run, run_all};

const PERSONALIZE_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
const EXPLORER_ADV_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced";

pub(crate) const AUDIO_PRELUDE: &str = "Add-Type -TypeDefinition 'using System;using System.Runtime.InteropServices;[Guid(\"5CDF2C82-841E-4546-9722-0CF74078229A\"),InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]interface IAudioEndpointVolume{[PreserveSig]int a();[PreserveSig]int b();[PreserveSig]int c();[PreserveSig]int d();[PreserveSig]int SetMasterVolumeLevelScalar(float f,Guid g);[PreserveSig]int f();[PreserveSig]int GetMasterVolumeLevelScalar(out float f);[PreserveSig]int h();[PreserveSig]int i();[PreserveSig]int j();[PreserveSig]int k();[PreserveSig]int SetMute([MarshalAs(UnmanagedType.Bool)]bool m,Guid g);[PreserveSig]int GetMute(out bool m);}[Guid(\"D666063F-1587-4E43-81F1-B948E807363F\"),InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]interface IMMDevice{[PreserveSig]int Activate(ref Guid id,int c,IntPtr p,[MarshalAs(UnmanagedType.IUnknown)]out object o);}[Guid(\"A95664D2-9614-4F35-A746-DE8DB63617E6\"),InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]interface IMMDeviceEnumerator{[PreserveSig]int a();[PreserveSig]int GetDefaultAudioEndpoint(int d,int r,out IMMDevice e);}[ComImport,Guid(\"BCDE0395-E52F-467C-8E3D-C4579291692E\")]class MMDeviceEnumeratorComObject{}public class SparkAudio{static IAudioEndpointVolume V(){var e=(IMMDeviceEnumerator)(new MMDeviceEnumeratorComObject());IMMDevice d;if (e.GetDefaultAudioEndpoint(0, 1, out d) != 0 || d == null) return null;var g=typeof(IAudioEndpointVolume).GUID;object o;if (d.Activate(ref g,23,IntPtr.Zero,out o) != 0 || o == null) return null;return(IAudioEndpointVolume)o;}public static string Get(){var e=(IMMDeviceEnumerator)(new MMDeviceEnumeratorComObject());IMMDevice d;if (e.GetDefaultAudioEndpoint(0, 1, out d) != 0 || d == null) return \"0:0\";var v=V();if (v == null) return \"0:0\";float l;bool m;v.GetMasterVolumeLevelScalar(out l);v.GetMute(out m);return(m?\"1\":\"0\")+\":\"+Math.Round(l*100);}public static void Mute(bool m){var v=V();if (v != null) v.SetMute(m,Guid.Empty);}public static void Set(int p){var v=V();if (v == null) return;v.SetMute(false,Guid.Empty);v.SetMasterVolumeLevelScalar(p/100f,Guid.Empty);}}';";

const THEME_NOTIFY_SCRIPT: &str = "Add-Type -TypeDefinition 'using System;using System.Runtime.InteropServices;public class SparkThemeNotify{[DllImport(\"user32.dll\",CharSet=CharSet.Unicode)]static extern IntPtr SendMessageTimeout(IntPtr h,uint m,UIntPtr w,string l,uint f,uint t,out UIntPtr r);public static void Run(){UIntPtr r;SendMessageTimeout((IntPtr)0xffff,0x001A,UIntPtr.Zero,\"ImmersiveColorSet\",2,1000,out r);}}';[SparkThemeNotify]::Run()";

const EXPLORER_NOTIFY_SCRIPT: &str = "Add-Type -TypeDefinition 'using System;using System.Runtime.InteropServices;public class SparkShellNotify{[DllImport(\"shell32.dll\")]static extern void SHChangeNotify(int e,uint f,IntPtr a,IntPtr b);[DllImport(\"user32.dll\",CharSet=CharSet.Unicode)]static extern IntPtr SendMessageTimeout(IntPtr h,uint m,UIntPtr w,string l,uint f,uint t,out UIntPtr r);public static void Run(){SHChangeNotify(0x08000000,0,IntPtr.Zero,IntPtr.Zero);UIntPtr r;SendMessageTimeout((IntPtr)0xffff,0x001A,UIntPtr.Zero,\"ShellState\",2,1000,out r);}}';[SparkShellNotify]::Run()";

pub(crate) const WINRT_WIFI_PRELUDE: &str = "[Windows.Devices.Radios.Radio,Windows.System.Devices,ContentType=WindowsRuntime]|Out-Null;[Windows.Devices.Radios.RadioAccessStatus,Windows.System.Devices,ContentType=WindowsRuntime]|Out-Null;Add-Type -AssemblyName System.Runtime.WindowsRuntime;$at=([System.WindowsRuntimeSystemExtensions].GetMethods()|Where-Object{$_.Name -eq 'AsTask' -and $_.GetParameters().Count -eq 1 -and $_.GetParameters()[0].ParameterType.Name -eq 'IAsyncOperation`1'})[0];function Await($o,$t){$m=$at.MakeGenericMethod($t);$k=$m.Invoke($null,@($o));$k.Wait(-1)|Out-Null;$k.Result};";

const KEEP_AWAKE_SCRIPT: &str = "Add-Type -MemberDefinition '[DllImport(\"kernel32.dll\")]public static extern uint SetThreadExecutionState(uint f);' -Name SparkPwr -Namespace Win32;[Win32.SparkPwr]::SetThreadExecutionState(0x80000003)|Out-Null;while($true){Start-Sleep -Seconds 30;[Win32.SparkPwr]::SetThreadExecutionState(0x80000003)|Out-Null}";

pub(crate) fn snapshot(
    host: &(impl HostApi + ?Sized),
    controls: &[Control],
) -> Result<Snapshot, String> {
    let mut snap = Snapshot::default();
    if (controls.contains(&Control::DarkMode) || controls.contains(&Control::Appearance))
        && let Some(val) = reg_query_dword(host, PERSONALIZE_KEY, "AppsUseLightTheme")?
    {
        snap.dark = val == 0;
    }
    if controls.contains(&Control::Wifi) {
        let (prog, args) = windows_winrt_wifi_get_cmd();
        let refs: Vec<&str> = args.iter().map(String::as_str).collect();
        let winrt = read(host, prog, &refs)?;
        if let Some(enabled) = parse_winrt_wifi(&winrt.stdout, winrt.ok) {
            snap.wifi_device = Some("Wi-Fi".into());
            snap.wifi_on = enabled;
        } else {
            let out = read(host, "netsh", &["interface", "show", "interface"])?;
            if out.ok
                && let Some((iface, enabled)) = parse_netsh_wifi(&out.stdout)
            {
                snap.wifi_device = Some(iface);
                snap.wifi_on = enabled;
            }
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
    if controls.contains(&Control::HiddenFiles)
        && let Some(val) = reg_query_dword(host, EXPLORER_ADV_KEY, "Hidden")?
    {
        snap.hidden_files = val == 1;
    }
    if controls.contains(&Control::FileExtensions)
        && let Some(val) = reg_query_dword(host, EXPLORER_ADV_KEY, "HideFileExt")?
    {
        snap.file_extensions = val == 0;
    }
    if controls.contains(&Control::DesktopIcons)
        && let Some(val) = reg_query_dword(host, EXPLORER_ADV_KEY, "HideIcons")?
    {
        snap.desktop_icons = val == 0;
    }
    if controls.contains(&Control::KeepAwake) {
        snap.keep_awake = host.kv_get(KEEP).as_deref() == Some("1");
    }
    super::windows_extra::fill_snapshot(host, controls, &mut snap)?;
    Ok(snap)
}

pub(crate) fn reg_query_dword(
    host: &(impl HostApi + ?Sized),
    key: &str,
    value_name: &str,
) -> Result<Option<u32>, String> {
    let out = read(host, "reg", &["query", key, "/v", value_name])?;
    Ok(out
        .ok
        .then(|| parse_reg_dword(&out.stdout, value_name))
        .flatten())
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
            "light" | "dark" => {
                let dark = payload == "dark";
                run_all(host, &windows_dark_mode_cmds(dark))?;
                Ok(format!(
                    "Appearance set to {}",
                    if dark { "Dark" } else { "Light" }
                ))
            }
            other => Err(format!("unsupported appearance `{other}`")),
        },
        "direct:wifi" => {
            let on = on_off(payload)?;
            let winrt = windows_winrt_wifi_set_cmd(on);
            if run_all(host, &[winrt]).is_err() {
                let out = read(host, "netsh", &["interface", "show", "interface"])?;
                let iface = parse_netsh_wifi(&out.stdout)
                    .map(|(name, _)| name)
                    .ok_or_else(|| "Wi-Fi device not found".to_owned())?;
                run_all(host, &[windows_wifi_cmd(&iface, on)])?;
            }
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
            apply_explorer_toggle(host, payload, windows_hidden_files_cmd, "Hidden files")
        }
        "direct:finder-file-extensions" => apply_explorer_toggle(
            host,
            payload,
            windows_file_extensions_cmd,
            "File extensions",
        ),
        "direct:finder-desktop-icons" => {
            apply_explorer_toggle(host, payload, windows_desktop_icons_cmd, "Desktop icons")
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
        "direct:bluetooth"
        | "direct:mic-mute"
        | "direct:do-not-disturb"
        | "direct:media-play-pause"
        | "direct:media-next"
        | "direct:media-previous" => super::windows_extra::apply(host, action_id, payload),
        other => Err(format!("unsupported system action `{other}`")),
    }
}

fn apply_explorer_toggle(
    host: &(impl HostApi + ?Sized),
    payload: &str,
    build_reg: fn(bool) -> (&'static str, Vec<String>),
    label: &str,
) -> Result<String, String> {
    let show = on_off(payload)?;
    run_all(host, &[build_reg(show), windows_explorer_notify_cmd()])?;
    Ok(format!("{label} {}", if show { "shown" } else { "hidden" }))
}

pub(crate) fn windows_dark_mode_cmds(dark: bool) -> Vec<(&'static str, Vec<String>)> {
    let light_val = if dark { "0" } else { "1" };
    vec![
        reg_dword_cmd(PERSONALIZE_KEY, "AppsUseLightTheme", light_val),
        reg_dword_cmd(PERSONALIZE_KEY, "SystemUsesLightTheme", light_val),
        windows_theme_notify_cmd(),
    ]
}

pub(crate) fn windows_theme_notify_cmd() -> (&'static str, Vec<String>) {
    powershell_cmd(THEME_NOTIFY_SCRIPT)
}

pub(crate) fn windows_explorer_notify_cmd() -> (&'static str, Vec<String>) {
    powershell_cmd(EXPLORER_NOTIFY_SCRIPT)
}

pub(crate) fn windows_winrt_wifi_get_cmd() -> (&'static str, Vec<String>) {
    let script = format!(
        "{WINRT_WIFI_PRELUDE}$rs=Await ([Windows.Devices.Radios.Radio]::GetRadiosAsync()) ([System.Collections.Generic.IReadOnlyList[Windows.Devices.Radios.Radio]]);$w=$rs|Where-Object{{$_.Kind -eq 'WiFi'}}|Select-Object -First 1;if($null -eq $w){{exit 1}};if($w.State -eq 'On'){{'On'}}else{{'Off'}}"
    );
    powershell_cmd(&script)
}

pub(crate) fn windows_winrt_wifi_set_cmd(on: bool) -> (&'static str, Vec<String>) {
    let state = if on { "On" } else { "Off" };
    let script = format!(
        "{WINRT_WIFI_PRELUDE}$acc=Await ([Windows.Devices.Radios.Radio]::RequestAccessAsync()) ([Windows.Devices.Radios.RadioAccessStatus]);if($acc -ne 'Allowed'){{exit 1}};$rs=Await ([Windows.Devices.Radios.Radio]::GetRadiosAsync()) ([System.Collections.Generic.IReadOnlyList[Windows.Devices.Radios.Radio]]);$w=$rs|Where-Object{{$_.Kind -eq 'WiFi'}}|Select-Object -First 1;if($null -eq $w){{exit 1}};$st=Await ($w.SetStateAsync('{state}')) ([Windows.Devices.Radios.RadioAccessStatus]);if($st -ne 'Allowed'){{exit 1}}"
    );
    powershell_cmd(&script)
}

pub(crate) fn windows_wifi_cmd(iface: &str, on: bool) -> (&'static str, Vec<String>) {
    let admin = if on {
        "admin=enabled"
    } else {
        "admin=disabled"
    };
    cmd(
        "netsh",
        &[
            "interface",
            "set",
            "interface",
            &format!("name={iface}"),
            admin,
        ],
    )
}

pub(crate) fn windows_mute_cmd(muted: bool) -> (&'static str, Vec<String>) {
    let arg = if muted { "$true" } else { "$false" };
    powershell_cmd(&format!("{AUDIO_PRELUDE}[SparkAudio]::Mute({arg})"))
}

pub(crate) fn windows_volume_cmd(payload: &str) -> Result<(&'static str, Vec<String>), String> {
    let script = match payload {
        "mute" => format!("{AUDIO_PRELUDE}[SparkAudio]::Mute($true)"),
        "25" | "50" | "75" | "100" => format!("{AUDIO_PRELUDE}[SparkAudio]::Set({payload})"),
        other => return Err(format!("unsupported volume `{other}`")),
    };
    Ok(powershell_cmd(&script))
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

pub(crate) fn powershell_cmd(script: &str) -> (&'static str, Vec<String>) {
    cmd(
        "powershell",
        &["-NoProfile", "-NonInteractive", "-Command", script],
    )
}

pub(crate) fn reg_dword_cmd(
    key: &str,
    value_name: &str,
    dword: &str,
) -> (&'static str, Vec<String>) {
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
        let mut parts = line.split_whitespace();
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

pub(crate) fn parse_winrt_wifi(stdout: &str, ok: bool) -> Option<bool> {
    if !ok {
        return None;
    }
    match stdout.trim().to_ascii_lowercase().as_str() {
        "on" | "1" | "true" => Some(true),
        "off" | "0" | "false" => Some(false),
        _ => None,
    }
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
        let name = tokens[3..].join(" ");
        let lower = name.to_ascii_lowercase();
        if lower == "wi-fi" || lower == "wifi" || lower == "wlan" || lower.starts_with("wi-fi ") {
            return Some((name, tokens[0].eq_ignore_ascii_case("enabled")));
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
