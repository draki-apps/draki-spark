use spark_plugin_guest::{
    ActionKind, ChoicesControl, ControlChoice, ItemAction, ItemControl, ResultItem, ToggleControl,
    action_exec,
};

use super::controls::{Control, HostOs};
use super::run::Snapshot;

pub(crate) fn build_for_os(
    os: HostOs,
    controls: &[Control],
    snap: &Snapshot,
    limit: u32,
) -> Vec<ResultItem> {
    let mut items: Vec<ResultItem> = controls
        .iter()
        .copied()
        .map(|control| item(os, control, snap))
        .collect();
    items.sort_by(|left, right| {
        left.title
            .cmp(&right.title)
            .then_with(|| left.id.cmp(&right.id))
    });
    if limit > 0 {
        items.truncate(usize::try_from(limit).unwrap_or(items.len()));
    }
    items
}

fn item(os: HostOs, control: Control, snap: &Snapshot) -> ResultItem {
    match control {
        Control::DarkMode => toggle(
            control,
            snap.dark,
            if snap.auto && matches!(os, HostOs::Macos) {
                "Auto"
            } else if snap.dark {
                "On"
            } else {
                "Off"
            },
            if snap.dark { "off" } else { "on" },
        ),
        Control::Appearance => {
            let options: &[(&str, &str)] = if matches!(os, HostOs::Windows) {
                &[("light", "Light"), ("dark", "Dark")]
            } else {
                &[("light", "Light"), ("dark", "Dark"), ("auto", "Auto")]
            };
            let (selected, label) = if snap.auto && !matches!(os, HostOs::Windows) {
                ("auto", "Auto")
            } else if snap.dark {
                ("dark", "Dark")
            } else {
                ("light", "Light")
            };
            choices(control, selected, label, options)
        }
        Control::Wifi => toggle(
            control,
            snap.wifi_on && snap.wifi_device.is_some(),
            if snap.wifi_device.is_none() {
                "No Wi-Fi device"
            } else if snap.wifi_on {
                "On"
            } else {
                "Off"
            },
            if snap.wifi_on { "off" } else { "on" },
        ),
        Control::Bluetooth => toggle(
            control,
            snap.bluetooth_on && snap.bluetooth_available,
            if !snap.bluetooth_available {
                "No Bluetooth adapter"
            } else if snap.bluetooth_on {
                "On"
            } else {
                "Off"
            },
            if snap.bluetooth_on { "off" } else { "on" },
        ),
        Control::Mute => toggle(
            control,
            snap.muted,
            if snap.muted { "Muted" } else { "Unmuted" },
            if snap.muted { "off" } else { "on" },
        ),
        Control::Volume => {
            let selected = volume_choice(snap.output_volume, snap.muted);
            let subtitle = if selected == "mute" {
                "Muted".to_owned()
            } else {
                format!("{selected}%")
            };
            choices(
                control,
                selected,
                &subtitle,
                &[
                    ("mute", "Mute"),
                    ("25", "25%"),
                    ("50", "50%"),
                    ("75", "75%"),
                    ("100", "100%"),
                ],
            )
        }
        Control::MicMute => toggle(
            control,
            snap.mic_muted,
            if snap.mic_muted { "Muted" } else { "Unmuted" },
            if snap.mic_muted { "off" } else { "on" },
        ),
        Control::DoNotDisturb => toggle(
            control,
            snap.do_not_disturb,
            if snap.do_not_disturb { "On" } else { "Off" },
            if snap.do_not_disturb { "off" } else { "on" },
        ),
        Control::MediaPlayPause => action_only(
            control,
            match snap.media_playing {
                Some(true) => "Playing",
                Some(false) => "Paused",
                None => "Toggle active media playback",
            },
            "toggle",
        ),
        Control::MediaNextTrack => action_only(control, "Skip to next track", "next"),
        Control::MediaPreviousTrack => action_only(control, "Return to previous track", "previous"),
        Control::DockAutoHide => toggle(
            control,
            snap.dock_autohide,
            if snap.dock_autohide { "On" } else { "Off" },
            if snap.dock_autohide { "off" } else { "on" },
        ),
        Control::DockPosition => {
            let selected = dock_orientation(&snap.dock_position);
            let subtitle = match selected {
                "left" => "Left",
                "right" => "Right",
                _ => "Bottom",
            };
            choices(
                control,
                selected,
                subtitle,
                &[("left", "Left"), ("bottom", "Bottom"), ("right", "Right")],
            )
        }
        Control::HiddenFiles => toggle(
            control,
            snap.hidden_files,
            if snap.hidden_files { "Shown" } else { "Hidden" },
            if snap.hidden_files { "off" } else { "on" },
        ),
        Control::FileExtensions => toggle(
            control,
            snap.file_extensions,
            if snap.file_extensions {
                "Shown"
            } else {
                "Hidden"
            },
            if snap.file_extensions { "off" } else { "on" },
        ),
        Control::DesktopIcons => toggle(
            control,
            snap.desktop_icons,
            if snap.desktop_icons {
                "Shown"
            } else {
                "Hidden"
            },
            if snap.desktop_icons { "off" } else { "on" },
        ),
        Control::KeepAwake => toggle(
            control,
            snap.keep_awake,
            if snap.keep_awake { "On" } else { "Off" },
            if snap.keep_awake { "off" } else { "on" },
        ),
    }
}

fn action_only(control: Control, subtitle: &str, payload: &str) -> ResultItem {
    draft(control, subtitle, exec(control, payload), None)
}

fn toggle(control: Control, checked: bool, subtitle: &str, payload: &str) -> ResultItem {
    let action = exec(control, payload);
    draft(
        control,
        subtitle,
        action.clone(),
        Some(ItemControl::Toggle(ToggleControl { checked, action })),
    )
}

fn choices(
    control: Control,
    selected: &str,
    subtitle: &str,
    options: &[(&str, &str)],
) -> ResultItem {
    let options: Vec<ControlChoice> = options
        .iter()
        .map(|(value, label)| ControlChoice {
            value: (*value).into(),
            label: (*label).into(),
            action: exec(control, value),
        })
        .collect();
    let primary = next(&options, selected).action.clone();
    draft(
        control,
        subtitle,
        primary,
        Some(ItemControl::Choices(ChoicesControl {
            selected: selected.into(),
            options,
        })),
    )
}

fn draft(
    control: Control,
    subtitle: &str,
    primary: ItemAction,
    control_ui: Option<ItemControl>,
) -> ResultItem {
    ResultItem {
        id: format!("os-system:{}", control.id()),
        title: control.title().into(),
        subtitle: subtitle.into(),
        icon_key: control.icon().into(),
        badge: None,
        path: None,
        preview_text: None,
        autocomplete: None,
        score: 1_000,
        primary_action: primary,
        secondary_actions: Vec::new(),
        control: control_ui,
    }
}

fn exec(control: Control, payload: &str) -> ItemAction {
    let mut action = action_exec(control.id(), control.title(), payload);
    action.kind = ActionKind::PluginExecute;
    action
}

fn next<'a>(options: &'a [ControlChoice], selected: &str) -> &'a ControlChoice {
    let index = options
        .iter()
        .position(|choice| choice.value == selected)
        .unwrap_or(0);
    &options[(index + 1) % options.len()]
}

pub(crate) fn volume_choice(volume: u8, muted: bool) -> &'static str {
    if muted || volume == 0 {
        return "mute";
    }
    let nearest = [25_u8, 50, 75, 100]
        .into_iter()
        .min_by_key(|step| (i16::from(volume) - i16::from(*step)).abs())
        .unwrap_or(50);
    match nearest {
        25 => "25",
        50 => "50",
        75 => "75",
        _ => "100",
    }
}

pub(crate) fn dock_orientation(raw: &str) -> &'static str {
    match raw.trim().to_ascii_lowercase().as_str() {
        "left" => "left",
        "right" => "right",
        _ => "bottom",
    }
}
