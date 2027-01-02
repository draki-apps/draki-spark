//! Linux (GNOME) daily-driver controls: Bluetooth, Mic Mute, Do Not Disturb, and MPRIS Media.

use spark_plugin_guest::HostApi;

use super::controls::Control;
use super::linux::parse_wpctl_volume;
use super::macos_extra::parse_media_playback_status;
use super::run::{Snapshot, cmd, on_off, read, run_all};

pub(crate) fn fill_snapshot(
    host: &(impl HostApi + ?Sized),
    controls: &[Control],
    snap: &mut Snapshot,
) -> Result<(), String> {
    if controls.contains(&Control::Bluetooth) {
        let bt = read(host, "rfkill", &["list", "bluetooth"])?;
        if let Some(on) = parse_rfkill_bluetooth(&bt.stdout, bt.ok) {
            snap.bluetooth_available = true;
            snap.bluetooth_on = on;
        }
    }
    if controls.contains(&Control::MicMute) {
        let wp = read(host, "wpctl", &["get-volume", "@DEFAULT_AUDIO_SOURCE@"])?;
        if wp.ok
            && let Some((muted, vol)) = parse_wpctl_volume(&wp.stdout)
        {
            snap.mic_muted = muted;
            snap.input_volume = Some(vol);
        } else {
            let pactl = read(host, "pactl", &["get-source-mute", "@DEFAULT_SOURCE@"])?;
            snap.mic_muted = pactl.ok && pactl.stdout.to_ascii_lowercase().contains("yes");
        }
    }
    if controls.contains(&Control::DoNotDisturb) {
        let banners = read(
            host,
            "gsettings",
            &["get", "org.gnome.desktop.notifications", "show-banners"],
        )?;
        snap.do_not_disturb = parse_gnome_show_banners_as_dnd(&banners.stdout, banners.ok);
    }
    if controls.contains(&Control::MediaPlayPause) {
        let status = read(host, "playerctl", &["status"])?;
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
            run_all(host, &[rfkill_bluetooth_cmd(on)])?;
            Ok(format!("Bluetooth {}", if on { "on" } else { "off" }))
        }
        "direct:mic-mute" => {
            let (primary, toast) = wpctl_mic_mute_cmd(payload)?;
            if run_all(host, &[primary]).is_err() {
                let fallback = pactl_mic_mute_cmd(payload)?;
                run_all(host, &[fallback])?;
            }
            Ok(toast.into())
        }
        "direct:do-not-disturb" => {
            let on = on_off(payload)?;
            run_all(host, &[gnome_dnd_cmd(on)])?;
            Ok(if on {
                "Do Not Disturb on"
            } else {
                "Do Not Disturb off"
            }
            .into())
        }
        "direct:media-play-pause" | "direct:media-next" | "direct:media-previous" => {
            let (command, toast) = playerctl_media_cmd(action_id)?;
            run_all(host, &[command])?;
            Ok(toast.into())
        }
        other => Err(format!("unsupported system action `{other}`")),
    }
}

pub(crate) fn rfkill_bluetooth_cmd(on: bool) -> (&'static str, Vec<String>) {
    cmd(
        "rfkill",
        &[if on { "unblock" } else { "block" }, "bluetooth"],
    )
}

pub(crate) fn wpctl_mic_mute_cmd(
    payload: &str,
) -> Result<((&'static str, Vec<String>), &'static str), String> {
    let (flag, toast) = match payload {
        "on" => ("1", "Microphone muted"),
        "off" => ("0", "Microphone unmuted"),
        "toggle" => ("toggle", "Microphone mute toggled"),
        other => return Err(format!("unsupported toggle `{other}`")),
    };
    Ok((
        cmd("wpctl", &["set-mute", "@DEFAULT_AUDIO_SOURCE@", flag]),
        toast,
    ))
}

pub(crate) fn pactl_mic_mute_cmd(payload: &str) -> Result<(&'static str, Vec<String>), String> {
    let flag = match payload {
        "on" => "1",
        "off" => "0",
        "toggle" => "toggle",
        other => return Err(format!("unsupported toggle `{other}`")),
    };
    Ok(cmd("pactl", &["set-source-mute", "@DEFAULT_SOURCE@", flag]))
}

pub(crate) fn gnome_dnd_cmd(dnd_on: bool) -> (&'static str, Vec<String>) {
    cmd(
        "gsettings",
        &[
            "set",
            "org.gnome.desktop.notifications",
            "show-banners",
            if dnd_on { "false" } else { "true" },
        ],
    )
}

pub(crate) fn playerctl_media_cmd(
    action_id: &str,
) -> Result<((&'static str, Vec<String>), &'static str), String> {
    let (sub, toast) = match action_id {
        "direct:media-play-pause" => ("play-pause", "Toggled media playback"),
        "direct:media-next" => ("next", "Skipped to next track"),
        "direct:media-previous" => ("previous", "Returned to previous track"),
        other => return Err(format!("unsupported media action `{other}`")),
    };
    Ok((cmd("playerctl", &[sub]), toast))
}

pub(crate) fn parse_rfkill_bluetooth(stdout: &str, ok: bool) -> Option<bool> {
    if !ok {
        return None;
    }
    let lower = stdout.to_ascii_lowercase();
    if !lower.contains("bluetooth") && !lower.contains("blocked:") {
        return None;
    }
    let blocked = lower.contains("soft blocked: yes") || lower.contains("hard blocked: yes");
    Some(!blocked)
}

pub(crate) fn parse_gnome_show_banners_as_dnd(stdout: &str, ok: bool) -> bool {
    if !ok {
        return false;
    }
    stdout
        .trim()
        .trim_matches('\'')
        .eq_ignore_ascii_case("false")
}
