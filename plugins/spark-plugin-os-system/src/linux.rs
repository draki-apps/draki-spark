//! Linux (GNOME) system settings snapshot, parsers, and command builders.

use spark_plugin_guest::HostApi;

use super::controls::Control;
use super::run::{KEEP, Snapshot, cmd, on_off, read, request, run, run_all};

pub(crate) fn snapshot(
    host: &(impl HostApi + ?Sized),
    controls: &[Control],
) -> Result<Snapshot, String> {
    let mut snap = Snapshot::default();
    if controls.contains(&Control::DarkMode) || controls.contains(&Control::Appearance) {
        let scheme = read(
            host,
            "gsettings",
            &["get", "org.gnome.desktop.interface", "color-scheme"],
        )?;
        let (dark, auto) = parse_gnome_color_scheme(&scheme.stdout, scheme.ok);
        snap.dark = dark;
        snap.auto = auto;
    }
    if controls.contains(&Control::Wifi) {
        let radio = read(host, "nmcli", &["radio", "wifi"])?;
        if let Some(on) = parse_nmcli_wifi(&radio.stdout, radio.ok) {
            snap.wifi_device = Some("wifi".into());
            snap.wifi_on = on;
        }
    }
    if controls.contains(&Control::Mute) || controls.contains(&Control::Volume) {
        let wp = read(host, "wpctl", &["get-volume", "@DEFAULT_AUDIO_SINK@"])?;
        if wp.ok
            && let Some((muted, vol)) = parse_wpctl_volume(&wp.stdout)
        {
            snap.muted = muted;
            snap.output_volume = vol;
        } else {
            let mute_out = read(host, "pactl", &["get-sink-mute", "@DEFAULT_SINK@"])?;
            let vol_out = read(host, "pactl", &["get-sink-volume", "@DEFAULT_SINK@"])?;
            let (muted, vol) = parse_pactl_audio(&mute_out.stdout, &vol_out.stdout);
            snap.muted = muted;
            snap.output_volume = vol;
        }
    }
    if controls.contains(&Control::HiddenFiles) {
        let nautilus = read(
            host,
            "gsettings",
            &["get", "org.gnome.nautilus.preferences", "show-hidden-files"],
        )?;
        if nautilus.ok {
            snap.hidden_files = nautilus.stdout.trim().eq_ignore_ascii_case("true");
        } else {
            let gtk = read(
                host,
                "gsettings",
                &["get", "org.gtk.gtk4.Settings.FileChooser", "show-hidden"],
            )?;
            snap.hidden_files = gtk.ok && gtk.stdout.trim().eq_ignore_ascii_case("true");
        }
    }
    if controls.contains(&Control::KeepAwake) {
        snap.keep_awake = host.kv_get(KEEP).as_deref() == Some("1");
    }
    super::linux_extra::fill_snapshot(host, controls, &mut snap)?;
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
            run_all(
                host,
                &[gnome_color_scheme_cmd(if dark { "dark" } else { "light" })?],
            )?;
            Ok(if dark {
                "Dark Mode on"
            } else {
                "Dark Mode off"
            }
            .into())
        }
        "direct:appearance" => {
            let command = gnome_color_scheme_cmd(payload)?;
            run_all(host, &[command])?;
            let label = match payload {
                "light" => "Light",
                "dark" => "Dark",
                _ => "Auto",
            };
            Ok(format!("Appearance set to {label}"))
        }
        "direct:wifi" => {
            let on = on_off(payload)?;
            run_all(host, &[gnome_wifi_cmd(on)])?;
            Ok(format!("Wi-Fi {}", if on { "on" } else { "off" }))
        }
        "direct:mute" => {
            let muted = on_off(payload)?;
            let primary = wpctl_mute_cmd(muted);
            let refs: Vec<&str> = primary.1.iter().map(String::as_str).collect();
            if run(host, primary.0, &refs).is_err() {
                let fallback = pactl_mute_cmd(muted);
                run_all(host, &[fallback])?;
            }
            Ok(if muted {
                "Sound muted"
            } else {
                "Sound unmuted"
            }
            .into())
        }
        "direct:volume" => {
            let primary = wpctl_volume_cmds(payload)?;
            if run_all(host, &primary).is_err() {
                let fallback = pactl_volume_cmds(payload)?;
                run_all(host, &fallback)?;
            }
            Ok(if payload == "mute" {
                "Sound muted".into()
            } else {
                format!("Volume set to {payload}%")
            })
        }
        "direct:finder-hidden-files" => {
            let show = on_off(payload)?;
            let nautilus = gnome_nautilus_hidden_cmd(show);
            if run_all(host, std::slice::from_ref(&nautilus)).is_err() {
                let gtk = gnome_gtk_hidden_cmd(show);
                run_all(host, &[gtk])?;
            }
            Ok(format!(
                "Hidden files {}",
                if show { "shown" } else { "hidden" }
            ))
        }
        "direct:keep-awake" => {
            let on = on_off(payload)?;
            if on {
                let (program, args) = gnome_keep_awake_cmd();
                let refs: Vec<&str> = args.iter().map(String::as_str).collect();
                host.spawn_detached(&request(program, &refs))?;
                host.kv_set(KEEP, "1")?;
                Ok("Keep awake on".into())
            } else {
                let _ = run(host, "pkill", &["-f", GNOME_KEEP_AWAKE_PKILL_PATTERN]);
                host.kv_set(KEEP, "0")?;
                Ok("Keep awake off".into())
            }
        }
        "direct:bluetooth"
        | "direct:mic-mute"
        | "direct:do-not-disturb"
        | "direct:media-play-pause"
        | "direct:media-next"
        | "direct:media-previous" => super::linux_extra::apply(host, action_id, payload),
        other => Err(format!("unsupported system action `{other}`")),
    }
}

pub(crate) fn gnome_color_scheme_cmd(mode: &str) -> Result<(&'static str, Vec<String>), String> {
    let scheme = match mode {
        "dark" => "prefer-dark",
        "light" => "prefer-light",
        "auto" => "default",
        other => return Err(format!("unsupported appearance `{other}`")),
    };
    Ok(cmd(
        "gsettings",
        &["set", "org.gnome.desktop.interface", "color-scheme", scheme],
    ))
}

pub(crate) fn gnome_wifi_cmd(on: bool) -> (&'static str, Vec<String>) {
    cmd("nmcli", &["radio", "wifi", if on { "on" } else { "off" }])
}

pub(crate) fn wpctl_mute_cmd(muted: bool) -> (&'static str, Vec<String>) {
    cmd(
        "wpctl",
        &[
            "set-mute",
            "@DEFAULT_AUDIO_SINK@",
            if muted { "1" } else { "0" },
        ],
    )
}

pub(crate) fn pactl_mute_cmd(muted: bool) -> (&'static str, Vec<String>) {
    cmd(
        "pactl",
        &[
            "set-sink-mute",
            "@DEFAULT_SINK@",
            if muted { "1" } else { "0" },
        ],
    )
}

pub(crate) fn wpctl_volume_cmds(payload: &str) -> Result<Vec<(&'static str, Vec<String>)>, String> {
    match payload {
        "mute" => Ok(vec![wpctl_mute_cmd(true)]),
        "25" | "50" | "75" | "100" => Ok(vec![
            wpctl_mute_cmd(false),
            cmd(
                "wpctl",
                &["set-volume", "@DEFAULT_AUDIO_SINK@", &format!("{payload}%")],
            ),
        ]),
        other => Err(format!("unsupported volume `{other}`")),
    }
}

pub(crate) fn pactl_volume_cmds(payload: &str) -> Result<Vec<(&'static str, Vec<String>)>, String> {
    match payload {
        "mute" => Ok(vec![pactl_mute_cmd(true)]),
        "25" | "50" | "75" | "100" => Ok(vec![
            pactl_mute_cmd(false),
            cmd(
                "pactl",
                &["set-sink-volume", "@DEFAULT_SINK@", &format!("{payload}%")],
            ),
        ]),
        other => Err(format!("unsupported volume `{other}`")),
    }
}

pub(crate) fn gnome_nautilus_hidden_cmd(show: bool) -> (&'static str, Vec<String>) {
    cmd(
        "gsettings",
        &[
            "set",
            "org.gnome.nautilus.preferences",
            "show-hidden-files",
            if show { "true" } else { "false" },
        ],
    )
}

pub(crate) fn gnome_gtk_hidden_cmd(show: bool) -> (&'static str, Vec<String>) {
    cmd(
        "gsettings",
        &[
            "set",
            "org.gtk.gtk4.Settings.FileChooser",
            "show-hidden",
            if show { "true" } else { "false" },
        ],
    )
}

pub(crate) const GNOME_KEEP_AWAKE_PKILL_PATTERN: &str = "^(/[^ ]*/)?systemd-inhibit --what=idle:sleep --who=Spark --why=Keep awake enabled in Spark sleep infinity$";

pub(crate) fn gnome_keep_awake_cmd() -> (&'static str, Vec<String>) {
    cmd(
        "systemd-inhibit",
        &[
            "--what=idle:sleep",
            "--who=Spark",
            "--why=Keep awake enabled in Spark",
            "sleep",
            "infinity",
        ],
    )
}

pub(crate) fn parse_gnome_color_scheme(stdout: &str, ok: bool) -> (bool, bool) {
    if !ok {
        return (false, false);
    }
    let normalized = stdout.trim().trim_matches('\'').to_ascii_lowercase();
    match normalized.as_str() {
        "prefer-dark" => (true, false),
        "prefer-light" => (false, false),
        "default" => (false, true),
        _ => (false, false),
    }
}

pub(crate) fn parse_nmcli_wifi(stdout: &str, ok: bool) -> Option<bool> {
    if !ok {
        return None;
    }
    match stdout.trim().to_ascii_lowercase().as_str() {
        "enabled" => Some(true),
        "disabled" => Some(false),
        _ => None,
    }
}

pub(crate) fn parse_wpctl_volume(stdout: &str) -> Option<(bool, u8)> {
    let trimmed = stdout.trim();
    let rest = trimmed.strip_prefix("Volume:")?.trim();
    let muted = rest.to_ascii_uppercase().contains("[MUTED]");
    let number_token = rest.split_whitespace().next()?;
    let value: f64 = number_token.parse().ok()?;
    let pct = (value * 100.0).round().clamp(0.0, 100.0) as u8;
    Some((muted, pct))
}

pub(crate) fn parse_pactl_audio(mute_stdout: &str, vol_stdout: &str) -> (bool, u8) {
    let muted = mute_stdout.to_ascii_lowercase().contains("yes");
    let vol = vol_stdout
        .split_whitespace()
        .find_map(|token| token.strip_suffix('%')?.parse::<u16>().ok())
        .map(|v| v.min(100) as u8)
        .unwrap_or(50);
    (muted, vol)
}
