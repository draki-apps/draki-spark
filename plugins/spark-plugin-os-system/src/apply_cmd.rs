use spark_plugin_guest::HostApi;

use super::controls::HostOs;
use super::run::{appearance, bool_restart, cmd, on_off, read, request, run, run_all, wifi_device};

pub(crate) fn apply_for_os(
    host: &(impl HostApi + ?Sized),
    os: HostOs,
    action_id: &str,
    payload: &str,
) -> Result<String, String> {
    match os {
        HostOs::Macos => apply_macos(host, action_id, payload),
        HostOs::Linux => super::linux::apply(host, action_id, payload),
        HostOs::Windows => super::windows::apply(host, action_id, payload),
    }
}

fn apply_macos(
    host: &(impl HostApi + ?Sized),
    action_id: &str,
    payload: &str,
) -> Result<String, String> {
    match action_id {
        "direct:dark-mode" => {
            let dark = on_off(payload)?;
            run_all(host, &appearance(dark))?;
            Ok(if dark {
                "Dark Mode on"
            } else {
                "Dark Mode off"
            }
            .into())
        }
        "direct:appearance" => match payload {
            "light" => {
                run_all(host, &appearance(false))?;
                Ok("Appearance set to Light".into())
            }
            "dark" => {
                run_all(host, &appearance(true))?;
                Ok("Appearance set to Dark".into())
            }
            "auto" => {
                run_all(
                    host,
                    &[cmd(
                        "defaults",
                        &[
                            "write",
                            "-g",
                            "AppleInterfaceStyleSwitchesAutomatically",
                            "-bool",
                            "true",
                        ],
                    )],
                )?;
                Ok("Appearance set to Auto".into())
            }
            other => Err(format!("unsupported appearance `{other}`")),
        },
        "direct:wifi" => {
            let on = on_off(payload)?;
            let ports = read(host, "networksetup", &["-listallhardwareports"])?;
            let device =
                wifi_device(&ports.stdout).ok_or_else(|| "Wi-Fi device not found".to_owned())?;
            run(
                host,
                "networksetup",
                &["-setairportpower", &device, if on { "on" } else { "off" }],
            )?;
            Ok(format!("Wi-Fi {}", if on { "on" } else { "off" }))
        }
        "direct:mute" => {
            let muted = on_off(payload)?;
            let script = if muted {
                "set volume with output muted"
            } else {
                "set volume without output muted"
            };
            run(host, "osascript", &["-e", script])?;
            Ok(if muted {
                "Sound muted"
            } else {
                "Sound unmuted"
            }
            .into())
        }
        "direct:volume" => {
            let script = match payload {
                "mute" => "set volume with output muted".to_owned(),
                "25" | "50" | "75" | "100" => {
                    format!("set volume output volume {payload} without output muted")
                }
                other => return Err(format!("unsupported volume `{other}`")),
            };
            run(host, "osascript", &["-e", &script])?;
            Ok(if payload == "mute" {
                "Sound muted".into()
            } else {
                format!("Volume set to {payload}%")
            })
        }
        "direct:dock-autohide" => bool_restart(
            host,
            payload,
            "com.apple.dock",
            "autohide",
            "Dock",
            "Dock auto-hide",
        ),
        "direct:dock-position" => {
            if !matches!(payload, "left" | "bottom" | "right") {
                return Err(format!("unsupported dock position `{payload}`"));
            }
            run_all(
                host,
                &[
                    cmd(
                        "defaults",
                        &["write", "com.apple.dock", "orientation", payload],
                    ),
                    cmd("killall", &["Dock"]),
                ],
            )?;
            Ok(format!("Dock moved to {payload}"))
        }
        "direct:finder-hidden-files" => bool_restart(
            host,
            payload,
            "com.apple.finder",
            "AppleShowAllFiles",
            "Finder",
            "Hidden files",
        ),
        "direct:finder-file-extensions" => bool_restart(
            host,
            payload,
            "NSGlobalDomain",
            "AppleShowAllExtensions",
            "Finder",
            "File extensions",
        ),
        "direct:finder-desktop-icons" => bool_restart(
            host,
            payload,
            "com.apple.finder",
            "CreateDesktop",
            "Finder",
            "Desktop icons",
        ),
        "direct:keep-awake" => {
            let on = on_off(payload)?;
            if on {
                host.spawn_detached(&request("caffeinate", &["-d", "-i"]))?;
                host.kv_set(super::run::KEEP, "1")?;
                Ok("Keep awake on".into())
            } else {
                let _ = run(host, "killall", &["caffeinate"]);
                host.kv_set(super::run::KEEP, "0")?;
                Ok("Keep awake off".into())
            }
        }
        "direct:mic-mute"
        | "direct:do-not-disturb"
        | "direct:media-play-pause"
        | "direct:media-next"
        | "direct:media-previous" => super::macos_extra::apply(host, action_id, payload),
        other => Err(format!("unsupported system action `{other}`")),
    }
}
