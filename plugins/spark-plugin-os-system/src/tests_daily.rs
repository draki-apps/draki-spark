use spark_plugin_guest::{HostApi, ItemControl};

use super::linux_extra::{
    gnome_dnd_cmd, pactl_mic_mute_cmd, parse_gnome_show_banners_as_dnd, parse_rfkill_bluetooth,
    playerctl_media_cmd, rfkill_bluetooth_cmd, wpctl_mic_mute_cmd,
};
use super::macos_extra::{
    MIC_PREV_VOL_KEY, macos_focus_settings_fallback_cmd, macos_focus_toggle_cmd,
    macos_media_action_cmd, macos_media_status_cmd, macos_mic_volume_cmd,
    parse_media_playback_status,
};
use super::run::parse_macos_volume_settings;
use super::tests::{host, q};
use super::windows_extra::{
    MIC_AUDIO_PRELUDE, NOTIFICATIONS_KEY, TOASTS_ENABLED_VALUE, parse_windows_mic_mute,
    windows_dnd_cmds, windows_media_key_cmd, windows_media_status_cmd, windows_mic_get_cmd,
    windows_mic_mute_cmd, windows_winrt_bluetooth_get_cmd, windows_winrt_bluetooth_set_cmd,
};
use super::{execute_with, query_with};

#[test]
fn macos_daily_driver_media_mic_and_focus_builders_parsers_and_execution() {
    assert_eq!(
        parse_macos_volume_settings(
            "output volume:40, input volume:65, alert volume:100, output muted:false"
        ),
        (false, 40, Some(65))
    );
    assert_eq!(
        parse_macos_volume_settings("output volume:40, input volume:0, output muted:true"),
        (true, 40, Some(0))
    );
    assert_eq!(
        parse_macos_volume_settings("output volume:40, input volume:missing value"),
        (false, 40, None)
    );
    assert_eq!(parse_media_playback_status("playing\n", true), Some(true));
    assert_eq!(parse_media_playback_status("Paused\n", true), Some(false));
    assert_eq!(parse_media_playback_status("stopped\n", true), None);
    assert_eq!(parse_media_playback_status("playing\n", false), None);

    assert_eq!(
        macos_mic_volume_cmd(0).1,
        ["-e", "set volume input volume 0"]
    );
    let (play_cmd, play_toast) = macos_media_action_cmd("direct:media-play-pause").unwrap();
    assert_eq!(play_cmd.0, "osascript");
    assert!(play_cmd.1[3].contains("playpause") && play_cmd.1[3].contains("(16<<16)"));
    assert_eq!(play_toast, "Toggled media playback");
    let (next_cmd, _) = macos_media_action_cmd("direct:media-next").unwrap();
    assert!(next_cmd.1[3].contains("nextTrack") && next_cmd.1[3].contains("(17<<16)"));
    let (prev_cmd, _) = macos_media_action_cmd("direct:media-previous").unwrap();
    assert!(prev_cmd.1[3].contains("previousTrack") && prev_cmd.1[3].contains("(18<<16)"));
    assert!(macos_media_action_cmd("direct:unknown").is_err());

    let mut mac = host();
    mac.replies.insert(
        "osascript -e get volume settings".into(),
        (
            0,
            "output volume:40, input volume:68, alert volume:100, output muted:false".into(),
        ),
    );
    mac.replies.insert(
        "defaults read com.apple.controlcenter NSStatusItem Visible FocusModes".into(),
        (0, "1\n".into()),
    );
    let (ms_prog, ms_args) = macos_media_status_cmd();
    mac.replies.insert(
        format!("{ms_prog} {}", ms_args.join(" ")),
        (0, "playing\n".into()),
    );

    let mic_items = query_with(&mac, q(None, "microphone")).unwrap();
    assert_eq!(mic_items.len(), 1);
    assert_eq!(mic_items[0].title, "Mute Microphone");
    assert_eq!(mic_items[0].subtitle, "Unmuted");
    assert!(matches!(
        mic_items[0].control,
        Some(ItemControl::Toggle(ref t)) if !t.checked
    ));

    let dnd_items = query_with(&mac, q(None, "focus")).unwrap();
    assert_eq!(dnd_items.len(), 1);
    assert_eq!(dnd_items[0].subtitle, "On");

    let media_items = query_with(&mac, q(None, "play pause")).unwrap();
    assert_eq!(media_items[0].subtitle, "Playing");
    assert!(media_items[0].control.is_none());

    // Muting saves 68% input gain in KV and sets input volume 0; unmuting restores 68%.
    assert_eq!(
        execute_with(&mac, "direct:mic-mute", "on")
            .unwrap()
            .toast
            .as_deref(),
        Some("Microphone muted")
    );
    assert_eq!(mac.kv_get(MIC_PREV_VOL_KEY).as_deref(), Some("68"));
    assert!(
        mac.calls
            .borrow()
            .iter()
            .any(|(p, a)| { p == "osascript" && a == &["-e", "set volume input volume 0"] })
    );

    mac.calls.borrow_mut().clear();
    assert_eq!(
        execute_with(&mac, "direct:mic-mute", "off")
            .unwrap()
            .toast
            .as_deref(),
        Some("Microphone unmuted")
    );
    assert!(
        mac.calls
            .borrow()
            .iter()
            .any(|(p, a)| { p == "osascript" && a == &["-e", "set volume input volume 68"] })
    );

    assert_eq!(
        execute_with(&mac, "direct:media-next", "next")
            .unwrap()
            .toast
            .as_deref(),
        Some("Skipped to next track")
    );
    assert_eq!(
        execute_with(&mac, "direct:do-not-disturb", "off")
            .unwrap()
            .toast
            .as_deref(),
        Some("Do Not Disturb off")
    );

    // When Control Center UI scripting exits non-zero, falls back to opening Focus settings.
    let (focus_prog, focus_args) = macos_focus_toggle_cmd();
    mac.replies.insert(
        format!("{focus_prog} {}", focus_args.join(" ")),
        (1, String::new()),
    );
    mac.calls.borrow_mut().clear();
    assert_eq!(
        execute_with(&mac, "direct:do-not-disturb", "on")
            .unwrap()
            .toast
            .as_deref(),
        Some("Opened Focus settings")
    );
    let fb = macos_focus_settings_fallback_cmd();
    assert!(
        mac.calls
            .borrow()
            .iter()
            .any(|(p, a)| p == fb.0 && *a == fb.1)
    );
}

#[test]
fn linux_gnome_daily_driver_builders_parsers_and_fallbacks() {
    let rfkill_on = "0: hci0: Bluetooth\n\tSoft blocked: no\n\tHard blocked: no\n";
    let rfkill_soft = "0: hci0: Bluetooth\n\tSoft blocked: yes\n\tHard blocked: no\n";
    assert_eq!(parse_rfkill_bluetooth(rfkill_on, true), Some(true));
    assert_eq!(parse_rfkill_bluetooth(rfkill_soft, true), Some(false));
    assert_eq!(parse_rfkill_bluetooth("", true), None);
    assert_eq!(parse_rfkill_bluetooth(rfkill_on, false), None);

    assert!(parse_gnome_show_banners_as_dnd("false\n", true));
    assert!(!parse_gnome_show_banners_as_dnd("true\n", true));
    assert!(!parse_gnome_show_banners_as_dnd("false\n", false));

    assert_eq!(rfkill_bluetooth_cmd(true).1, ["unblock", "bluetooth"]);
    assert_eq!(rfkill_bluetooth_cmd(false).1, ["block", "bluetooth"]);
    assert_eq!(
        wpctl_mic_mute_cmd("toggle").unwrap().0.1,
        ["set-mute", "@DEFAULT_AUDIO_SOURCE@", "toggle"]
    );
    assert_eq!(
        pactl_mic_mute_cmd("on").unwrap().1,
        ["set-source-mute", "@DEFAULT_SOURCE@", "1"]
    );
    assert_eq!(
        gnome_dnd_cmd(true).1,
        [
            "set",
            "org.gnome.desktop.notifications",
            "show-banners",
            "false"
        ]
    );
    assert_eq!(
        playerctl_media_cmd("direct:media-play-pause").unwrap().0.1,
        ["play-pause"]
    );
    assert_eq!(
        playerctl_media_cmd("direct:media-next").unwrap().0.1,
        ["next"]
    );
    assert_eq!(
        playerctl_media_cmd("direct:media-previous").unwrap().0.1,
        ["previous"]
    );

    let mut linux = host();
    linux.os = "linux".into();
    linux
        .replies
        .insert("rfkill list bluetooth".into(), (0, rfkill_on.into()));
    linux.replies.insert(
        "wpctl get-volume @DEFAULT_AUDIO_SOURCE@".into(),
        (0, "Volume: 0.80 [MUTED]\n".into()),
    );
    linux.replies.insert(
        "gsettings get org.gnome.desktop.notifications show-banners".into(),
        (0, "false\n".into()),
    );
    linux
        .replies
        .insert("playerctl status".into(), (0, "Paused\n".into()));

    let bt = query_with(&linux, q(None, "bluetooth")).unwrap();
    assert_eq!(bt[0].subtitle, "On");
    let mic = query_with(&linux, q(None, "mic")).unwrap();
    assert_eq!(mic[0].subtitle, "Muted");
    let dnd = query_with(&linux, q(None, "dnd")).unwrap();
    assert_eq!(dnd[0].subtitle, "On");
    let media = query_with(&linux, q(None, "media")).unwrap();
    assert_eq!(media.len(), 3);
    assert_eq!(
        media
            .iter()
            .find(|i| i.id.ends_with("media-play-pause"))
            .unwrap()
            .subtitle,
        "Paused"
    );

    // wpctl failure falls back cleanly to pactl set-source-mute.
    linux.replies.insert(
        "wpctl set-mute @DEFAULT_AUDIO_SOURCE@ toggle".into(),
        (1, String::new()),
    );
    assert_eq!(
        execute_with(&linux, "direct:mic-mute", "toggle")
            .unwrap()
            .toast
            .as_deref(),
        Some("Microphone mute toggled")
    );
    assert!(
        linux.calls.borrow().iter().any(|(p, a)| {
            p == "pactl" && a == &["set-source-mute", "@DEFAULT_SOURCE@", "toggle"]
        })
    );
    assert_eq!(
        execute_with(&linux, "direct:bluetooth", "off")
            .unwrap()
            .toast
            .as_deref(),
        Some("Bluetooth off")
    );
    assert_eq!(
        execute_with(&linux, "direct:media-previous", "previous")
            .unwrap()
            .toast
            .as_deref(),
        Some("Returned to previous track")
    );
}

#[test]
fn windows_daily_driver_builders_parsers_and_execution() {
    assert!(MIC_AUDIO_PRELUDE.contains("GetDefaultAudioEndpoint(1,1,out d)"));
    assert_eq!(parse_windows_mic_mute("1\r\n", true), Some(true));
    assert_eq!(parse_windows_mic_mute("0\r\n", true), Some(false));
    assert_eq!(parse_windows_mic_mute("1", false), None);

    let (bt_get_p, bt_get_a) = windows_winrt_bluetooth_get_cmd();
    assert!(bt_get_a[3].contains("$_.Kind -eq 'Bluetooth'"));
    assert!(windows_winrt_bluetooth_set_cmd(true).1[3].contains("SetStateAsync('On')"));
    assert!(windows_mic_mute_cmd("on").unwrap().0.1[3].contains("[SparkMic]::Mute($true)"));
    assert!(windows_mic_mute_cmd("toggle").unwrap().0.1[3].contains("[SparkMic]::Toggle()"));
    let dnd_on = windows_dnd_cmds(true);
    assert!(dnd_on[0].1.contains(&TOASTS_ENABLED_VALUE.to_owned()));
    assert!(dnd_on[0].1.contains(&"0".to_owned()));
    assert!(
        windows_media_key_cmd("direct:media-play-pause")
            .unwrap()
            .0
            .1[3]
            .contains("0xB3")
    );
    assert!(windows_media_key_cmd("direct:media-next").unwrap().0.1[3].contains("0xB0"));
    assert!(windows_media_key_cmd("direct:media-previous").unwrap().0.1[3].contains("0xB1"));

    let mut win = host();
    win.os = "windows".into();
    win.replies.insert(
        format!("{bt_get_p} {}", bt_get_a.join(" ")),
        (0, "On\r\n".into()),
    );
    let (mic_p, mic_a) = windows_mic_get_cmd();
    win.replies
        .insert(format!("{mic_p} {}", mic_a.join(" ")), (0, "1\r\n".into()));
    win.replies.insert(
        format!("reg query {NOTIFICATIONS_KEY} /v {TOASTS_ENABLED_VALUE}"),
        (
            0,
            format!("    {TOASTS_ENABLED_VALUE}    REG_DWORD    0x0\r\n"),
        ),
    );
    let (ms_p, ms_a) = windows_media_status_cmd();
    win.replies.insert(
        format!("{ms_p} {}", ms_a.join(" ")),
        (0, "Playing\r\n".into()),
    );

    assert_eq!(
        query_with(&win, q(None, "bluetooth")).unwrap()[0].subtitle,
        "On"
    );
    assert_eq!(
        query_with(&win, q(None, "mic mute")).unwrap()[0].subtitle,
        "Muted"
    );
    assert_eq!(
        query_with(&win, q(None, "do not disturb")).unwrap()[0].subtitle,
        "On"
    );
    assert_eq!(
        query_with(&win, q(None, "play pause")).unwrap()[0].subtitle,
        "Playing"
    );

    assert_eq!(
        execute_with(&win, "direct:bluetooth", "off")
            .unwrap()
            .toast
            .as_deref(),
        Some("Bluetooth off")
    );
    assert_eq!(
        execute_with(&win, "direct:mic-mute", "off")
            .unwrap()
            .toast
            .as_deref(),
        Some("Microphone unmuted")
    );
    assert_eq!(
        execute_with(&win, "direct:do-not-disturb", "off")
            .unwrap()
            .toast
            .as_deref(),
        Some("Do Not Disturb off")
    );
    assert_eq!(
        execute_with(&win, "direct:media-play-pause", "toggle")
            .unwrap()
            .toast
            .as_deref(),
        Some("Toggled media playback")
    );
}
