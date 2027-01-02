//! macOS daily-driver controls: Mic Mute, Focus / Do Not Disturb, and Media Playback.

use spark_plugin_guest::HostApi;

use super::controls::Control;
use super::run::{Snapshot, bool_text, cmd, on_off, parse_macos_volume_settings, read, run_all};

pub(crate) const MIC_PREV_VOL_KEY: &str = "mic-prev-volume";
pub(crate) const DND_KV_KEY: &str = "macos-dnd";
const DEFAULT_RESTORE_MIC_VOL: u8 = 75;
const FOCUS_SETTINGS_URL: &str = "x-apple.systempreferences:com.apple.Focus-Settings.extension";

const JXA_MEDIA_STATUS: &str = "for(const n of [\"Spotify\",\"Music\"]){try{const a=Application(n);if(a.running())return String(a.playerState());}catch(_){}}return \"stopped\";";

pub(crate) fn fill_snapshot(
    host: &(impl HostApi + ?Sized),
    controls: &[Control],
    snap: &mut Snapshot,
) -> Result<(), String> {
    if controls.contains(&Control::DoNotDisturb) {
        let dnd = read(
            host,
            "defaults",
            &[
                "read",
                "com.apple.controlcenter",
                "NSStatusItem Visible FocusModes",
            ],
        )?;
        snap.do_not_disturb = if dnd.ok {
            bool_text(&dnd.stdout, true, false)
        } else {
            host.kv_get(DND_KV_KEY).as_deref() == Some("1")
        };
    }
    if controls.contains(&Control::MediaPlayPause) {
        let (prog, args) = macos_media_status_cmd();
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
        "direct:mic-mute" => apply_mic_mute(host, payload),
        "direct:do-not-disturb" => apply_focus(host, payload),
        "direct:media-play-pause" | "direct:media-next" | "direct:media-previous" => {
            let (command, toast) = macos_media_action_cmd(action_id)?;
            run_all(host, &[command])?;
            Ok(toast.into())
        }
        other => Err(format!("unsupported system action `{other}`")),
    }
}

fn apply_mic_mute(host: &(impl HostApi + ?Sized), payload: &str) -> Result<String, String> {
    let current = read(host, "osascript", &["-e", "get volume settings"])?;
    let (_, _, current_in) = parse_macos_volume_settings(&current.stdout);
    let mute = match payload {
        "toggle" => current_in != Some(0),
        other => on_off(other)?,
    };
    if mute {
        if let Some(level) = current_in.filter(|vol| *vol > 0) {
            let _ = host.kv_set(MIC_PREV_VOL_KEY, &level.to_string());
        }
        run_all(host, &[macos_mic_volume_cmd(0)])?;
        Ok("Microphone muted".into())
    } else {
        let restored = host
            .kv_get(MIC_PREV_VOL_KEY)
            .and_then(|val| val.trim().parse::<u8>().ok())
            .filter(|vol| *vol > 0)
            .map_or(DEFAULT_RESTORE_MIC_VOL, |vol| vol.min(100));
        run_all(host, &[macos_mic_volume_cmd(restored)])?;
        Ok("Microphone unmuted".into())
    }
}

fn apply_focus(host: &(impl HostApi + ?Sized), payload: &str) -> Result<String, String> {
    let on = on_off(payload)?;
    let primary = macos_focus_toggle_cmd();
    if run_all(host, &[primary]).is_ok() {
        let _ = host.kv_set(DND_KV_KEY, if on { "1" } else { "0" });
        return Ok(if on {
            "Do Not Disturb on"
        } else {
            "Do Not Disturb off"
        }
        .into());
    }
    run_all(host, &[macos_focus_settings_fallback_cmd()])?;
    Ok("Opened Focus settings".into())
}

pub(crate) fn macos_mic_volume_cmd(volume: u8) -> (&'static str, Vec<String>) {
    let clamped = volume.min(100);
    cmd(
        "osascript",
        &["-e", &format!("set volume input volume {clamped}")],
    )
}

pub(crate) fn macos_focus_toggle_cmd() -> (&'static str, Vec<String>) {
    let script = concat!(
        "tell application \"System Events\" to tell application process \"ControlCenter\"\n",
        "set cc to first menu bar item of menu bar 1 whose value of attribute \"AXIdentifier\" is \"com.apple.menuextra.controlcenter\"\n",
        "click cc\n",
        "delay 0.15\n",
        "set fc to first UI element of entire contents of window 1 whose value of attribute \"AXIdentifier\" is \"focus-checkbox\"\n",
        "click fc\n",
        "key code 53\n",
        "end tell"
    );
    cmd("osascript", &["-e", script])
}

pub(crate) fn macos_focus_settings_fallback_cmd() -> (&'static str, Vec<String>) {
    cmd("open", &[FOCUS_SETTINGS_URL])
}

pub(crate) fn macos_media_status_cmd() -> (&'static str, Vec<String>) {
    cmd(
        "osascript",
        &[
            "-l",
            "JavaScript",
            "-e",
            &format!("function run(){{{JXA_MEDIA_STATUS}}}"),
        ],
    )
}

pub(crate) fn macos_media_action_cmd(
    action_id: &str,
) -> Result<((&'static str, Vec<String>), &'static str), String> {
    let (method, nx_key, toast) = match action_id {
        "direct:media-play-pause" => ("playpause", 16_u8, "Toggled media playback"),
        "direct:media-next" => ("nextTrack", 17_u8, "Skipped to next track"),
        "direct:media-previous" => ("previousTrack", 18_u8, "Returned to previous track"),
        other => return Err(format!("unsupported media action `{other}`")),
    };
    let script = format!(
        "function run(){{for(const n of [\"Spotify\",\"Music\"]){{try{{const a=Application(n);if(a.running()){{a.{method}();return \"ok\";}}}}catch(_){{}}}}ObjC.import(\"Cocoa\");ObjC.import(\"ApplicationServices\");for(const f of [0xa,0xb]){{const e=$.NSEvent.otherEventWithTypeLocationModifierFlagsTimestampWindowNumberContextSubtypeData1Data2(14,$.NSMakePoint(0,0),f<<8,0,0,$(),8,({nx_key}<<16)|(f<<8),-1);$.CGEventPost(0,e.CGEvent);}}return \"key\";}}"
    );
    Ok((
        cmd("osascript", &["-l", "JavaScript", "-e", &script]),
        toast,
    ))
}

pub(crate) fn parse_media_playback_status(stdout: &str, ok: bool) -> Option<bool> {
    if !ok {
        return None;
    }
    match stdout.trim().to_ascii_lowercase().as_str() {
        "playing" => Some(true),
        "paused" => Some(false),
        _ => None,
    }
}
