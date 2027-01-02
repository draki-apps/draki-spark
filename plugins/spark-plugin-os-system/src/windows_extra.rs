//! Windows daily-driver controls: Bluetooth, CoreAudio Mic Mute, Do Not Disturb, and Media Keys.

use spark_plugin_guest::HostApi;

use super::controls::Control;
use super::macos_extra::parse_media_playback_status;
use super::run::{Snapshot, on_off, read, run_all};
use super::windows::{
    WINRT_WIFI_PRELUDE, parse_winrt_wifi, powershell_cmd, reg_dword_cmd, reg_query_dword,
};

pub(crate) const NOTIFICATIONS_KEY: &str =
    r"HKCU\Software\Microsoft\Windows\CurrentVersion\Notifications\Settings";
pub(crate) const TOASTS_ENABLED_VALUE: &str = "NOC_GLOBAL_SETTING_TOASTS_ENABLED";

pub(crate) const MIC_AUDIO_PRELUDE: &str = "Add-Type -TypeDefinition 'using System;using System.Runtime.InteropServices;[Guid(\"5CDF2C82-841E-4546-9722-0CF74078229A\"),InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]interface ISparkMicVol{[PreserveSig]int a();[PreserveSig]int b();[PreserveSig]int c();[PreserveSig]int d();[PreserveSig]int e();[PreserveSig]int f();[PreserveSig]int g();[PreserveSig]int h();[PreserveSig]int i();[PreserveSig]int j();[PreserveSig]int k();[PreserveSig]int SetMute([MarshalAs(UnmanagedType.Bool)]bool m,Guid g);[PreserveSig]int GetMute(out bool m);}[Guid(\"D666063F-1587-4E43-81F1-B948E807363F\"),InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]interface ISparkMicDev{[PreserveSig]int Activate(ref Guid id,int c,IntPtr p,[MarshalAs(UnmanagedType.IUnknown)]out object o);}[Guid(\"A95664D2-9614-4F35-A746-DE8DB63617E6\"),InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]interface ISparkMicEnum{[PreserveSig]int a();[PreserveSig]int GetDefaultAudioEndpoint(int d,int r,out ISparkMicDev e);}[ComImport,Guid(\"BCDE0395-E52F-467C-8E3D-C4579291692E\")]class SparkMicEnumCom{}public class SparkMic{static ISparkMicVol V(){var e=(ISparkMicEnum)(new SparkMicEnumCom());ISparkMicDev d;if(e.GetDefaultAudioEndpoint(1,1,out d)!=0||d==null){if(e.GetDefaultAudioEndpoint(1,0,out d)!=0||d==null)return null;}var g=typeof(ISparkMicVol).GUID;object o;if(d.Activate(ref g,23,IntPtr.Zero,out o)!=0||o==null)return null;return(ISparkMicVol)o;}public static string Get(){var v=V();if(v==null)return \"0\";bool m;v.GetMute(out m);return m?\"1\":\"0\";}public static void Mute(bool m){var v=V();if(v!=null)v.SetMute(m,Guid.Empty);}public static void Toggle(){var v=V();if(v==null)return;bool m;v.GetMute(out m);v.SetMute(!m,Guid.Empty);}}';";

const SETTINGS_NOTIFY_SCRIPT: &str = "Add-Type -TypeDefinition 'using System;using System.Runtime.InteropServices;public class SparkDndNotify{[DllImport(\"user32.dll\",CharSet=CharSet.Unicode)]static extern IntPtr SendMessageTimeout(IntPtr h,uint m,UIntPtr w,string l,uint f,uint t,out UIntPtr r);public static void Run(){UIntPtr r;SendMessageTimeout((IntPtr)0xffff,0x001A,UIntPtr.Zero,\"Windows.Data.Notifications\",2,1000,out r);}}';[SparkDndNotify]::Run()";

pub(crate) fn fill_snapshot(
    host: &(impl HostApi + ?Sized),
    controls: &[Control],
    snap: &mut Snapshot,
) -> Result<(), String> {
    if controls.contains(&Control::Bluetooth) {
        let (prog, args) = windows_winrt_bluetooth_get_cmd();
        let refs: Vec<&str> = args.iter().map(String::as_str).collect();
        let bt = read(host, prog, &refs)?;
        if let Some(enabled) = parse_winrt_wifi(&bt.stdout, bt.ok) {
            snap.bluetooth_available = true;
            snap.bluetooth_on = enabled;
        }
    }
    if controls.contains(&Control::MicMute) {
        let (prog, args) = windows_mic_get_cmd();
        let refs: Vec<&str> = args.iter().map(String::as_str).collect();
        let mic = read(host, prog, &refs)?;
        if let Some(muted) = parse_windows_mic_mute(&mic.stdout, mic.ok) {
            snap.mic_muted = muted;
        }
    }
    if controls.contains(&Control::DoNotDisturb)
        && let Some(val) = reg_query_dword(host, NOTIFICATIONS_KEY, TOASTS_ENABLED_VALUE)?
    {
        snap.do_not_disturb = val == 0;
    }
    if controls.contains(&Control::MediaPlayPause) {
        let (prog, args) = windows_media_status_cmd();
        let refs: Vec<&str> = args.iter().map(String::as_str).collect();
        let status = read(host, prog, &refs)?;
        snap.media_playing = parse_media_playback_status(&status.stdout, status.ok);
    }
    Ok(())
}

pub(crate) fn apply(
    host: &(impl HostApi + ?Sized),
    action_id: &str,
    payload: &str,
) -> Result<String, String> {
    match action_id {
        "direct:bluetooth" => {
            let on = on_off(payload)?;
            run_all(host, &[windows_winrt_bluetooth_set_cmd(on)])?;
            Ok(format!("Bluetooth {}", if on { "on" } else { "off" }))
        }
        "direct:mic-mute" => {
            let (command, toast) = windows_mic_mute_cmd(payload)?;
            run_all(host, &[command])?;
            Ok(toast.into())
        }
        "direct:do-not-disturb" => {
            let on = on_off(payload)?;
            run_all(host, &windows_dnd_cmds(on))?;
            Ok(if on {
                "Do Not Disturb on"
            } else {
                "Do Not Disturb off"
            }
            .into())
        }
        "direct:media-play-pause" | "direct:media-next" | "direct:media-previous" => {
            let (command, toast) = windows_media_key_cmd(action_id)?;
            run_all(host, &[command])?;
            Ok(toast.into())
        }
        other => Err(format!("unsupported system action `{other}`")),
    }
}

pub(crate) fn windows_winrt_bluetooth_get_cmd() -> (&'static str, Vec<String>) {
    let script = format!(
        "{WINRT_WIFI_PRELUDE}$rs=Await ([Windows.Devices.Radios.Radio]::GetRadiosAsync()) ([System.Collections.Generic.IReadOnlyList[Windows.Devices.Radios.Radio]]);$b=$rs|Where-Object{{$_.Kind -eq 'Bluetooth'}}|Select-Object -First 1;if($null -eq $b){{exit 1}};if($b.State -eq 'On'){{'On'}}else{{'Off'}}"
    );
    powershell_cmd(&script)
}

pub(crate) fn windows_winrt_bluetooth_set_cmd(on: bool) -> (&'static str, Vec<String>) {
    let state = if on { "On" } else { "Off" };
    let script = format!(
        "{WINRT_WIFI_PRELUDE}$acc=Await ([Windows.Devices.Radios.Radio]::RequestAccessAsync()) ([Windows.Devices.Radios.RadioAccessStatus]);if($acc -ne 'Allowed'){{exit 1}};$rs=Await ([Windows.Devices.Radios.Radio]::GetRadiosAsync()) ([System.Collections.Generic.IReadOnlyList[Windows.Devices.Radios.Radio]]);$b=$rs|Where-Object{{$_.Kind -eq 'Bluetooth'}}|Select-Object -First 1;if($null -eq $b){{exit 1}};$st=Await ($b.SetStateAsync('{state}')) ([Windows.Devices.Radios.RadioAccessStatus]);if($st -ne 'Allowed'){{exit 1}}"
    );
    powershell_cmd(&script)
}

pub(crate) fn windows_mic_get_cmd() -> (&'static str, Vec<String>) {
    powershell_cmd(&format!("{MIC_AUDIO_PRELUDE}[SparkMic]::Get()"))
}

pub(crate) fn windows_mic_mute_cmd(
    payload: &str,
) -> Result<((&'static str, Vec<String>), &'static str), String> {
    let (call, toast) = match payload {
        "on" => ("[SparkMic]::Mute($true)", "Microphone muted"),
        "off" => ("[SparkMic]::Mute($false)", "Microphone unmuted"),
        "toggle" => ("[SparkMic]::Toggle()", "Microphone mute toggled"),
        other => return Err(format!("unsupported toggle `{other}`")),
    };
    Ok((powershell_cmd(&format!("{MIC_AUDIO_PRELUDE}{call}")), toast))
}

pub(crate) fn windows_dnd_cmds(dnd_on: bool) -> Vec<(&'static str, Vec<String>)> {
    let toasts_enabled = if dnd_on { "0" } else { "1" };
    vec![
        reg_dword_cmd(NOTIFICATIONS_KEY, TOASTS_ENABLED_VALUE, toasts_enabled),
        powershell_cmd(SETTINGS_NOTIFY_SCRIPT),
    ]
}

pub(crate) fn windows_media_status_cmd() -> (&'static str, Vec<String>) {
    let script = format!(
        "{WINRT_WIFI_PRELUDE}[Windows.Media.Control.GlobalSystemMediaTransportControlsSessionManager,Windows.Media.Control,ContentType=WindowsRuntime]|Out-Null;$m=Await ([Windows.Media.Control.GlobalSystemMediaTransportControlsSessionManager]::RequestAsync()) ([Windows.Media.Control.GlobalSystemMediaTransportControlsSessionManager]);$s=$m.GetCurrentSession();if($null -eq $s){{'Stopped'}}else{{$s.GetPlaybackInfo().PlaybackStatus.ToString()}}"
    );
    powershell_cmd(&script)
}

pub(crate) fn windows_media_key_cmd(
    action_id: &str,
) -> Result<((&'static str, Vec<String>), &'static str), String> {
    let (vk_hex, toast) = match action_id {
        "direct:media-play-pause" => ("0xB3", "Toggled media playback"),
        "direct:media-next" => ("0xB0", "Skipped to next track"),
        "direct:media-previous" => ("0xB1", "Returned to previous track"),
        other => return Err(format!("unsupported media action `{other}`")),
    };
    let script = format!(
        "Add-Type -MemberDefinition '[DllImport(\"user32.dll\")]public static extern void keybd_event(byte v,byte s,uint f,UIntPtr e);' -Name SparkMediaKey -Namespace Win32;[Win32.SparkMediaKey]::keybd_event({vk_hex},0,0,[UIntPtr]::Zero);[Win32.SparkMediaKey]::keybd_event({vk_hex},0,2,[UIntPtr]::Zero)"
    );
    Ok((powershell_cmd(&script), toast))
}

pub(crate) fn parse_windows_mic_mute(stdout: &str, ok: bool) -> Option<bool> {
    if !ok {
        return None;
    }
    match stdout.lines().rev().find(|l| !l.trim().is_empty())?.trim() {
        "1" | "true" | "True" => Some(true),
        "0" | "false" | "False" => Some(false),
        _ => None,
    }
}
