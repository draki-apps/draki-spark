use super::linux::{
    GNOME_KEEP_AWAKE_PKILL_PATTERN, gnome_color_scheme_cmd, gnome_keep_awake_cmd,
    gnome_nautilus_hidden_cmd, gnome_wifi_cmd, pactl_volume_cmds, parse_gnome_color_scheme,
    parse_wpctl_volume, wpctl_volume_cmds,
};
use super::tests::{host, q};
use super::windows::{
    AUDIO_PRELUDE, parse_netsh_wifi, parse_reg_dword, parse_winrt_wifi, windows_dark_mode_cmds,
    windows_file_extensions_cmd, windows_hidden_files_cmd, windows_mute_cmd, windows_volume_cmd,
    windows_wifi_cmd, windows_winrt_wifi_get_cmd, windows_winrt_wifi_set_cmd,
};
use super::{execute_with, query_with};

#[test]
fn linux_gnome_builders_and_execution() {
    assert_eq!(
        parse_gnome_color_scheme("'prefer-dark'\n", true),
        (true, false)
    );
    assert_eq!(parse_gnome_color_scheme("'default'\n", true), (false, true));
    assert_eq!(
        parse_wpctl_volume("Volume: 0.75 [MUTED]\n"),
        Some((true, 75))
    );
    assert_eq!(
        gnome_color_scheme_cmd("dark").unwrap().1,
        [
            "set",
            "org.gnome.desktop.interface",
            "color-scheme",
            "prefer-dark"
        ]
    );
    assert_eq!(gnome_wifi_cmd(true).1, ["radio", "wifi", "on"]);
    assert_eq!(wpctl_volume_cmds("50").unwrap().len(), 2);
    assert_eq!(pactl_volume_cmds("25").unwrap()[1].0, "pactl");
    assert_eq!(
        gnome_nautilus_hidden_cmd(true).1,
        [
            "set",
            "org.gnome.nautilus.preferences",
            "show-hidden-files",
            "true"
        ]
    );
    assert_eq!(gnome_keep_awake_cmd().0, "systemd-inhibit");

    let mut linux = host();
    linux.os = "linux".into();
    linux.replies.insert(
        "gsettings get org.gnome.desktop.interface color-scheme".into(),
        (0, "'prefer-dark'\n".into()),
    );
    linux
        .replies
        .insert("nmcli radio wifi".into(), (0, "enabled\n".into()));
    linux.replies.insert(
        "wpctl get-volume @DEFAULT_AUDIO_SINK@".into(),
        (0, "Volume: 0.25\n".into()),
    );
    linux.replies.insert(
        "gsettings get org.gnome.nautilus.preferences show-hidden-files".into(),
        (0, "true\n".into()),
    );
    let items = query_with(&linux, q(Some("sys"), "")).unwrap();
    assert_eq!(items.len(), 13);
    assert!(!items.iter().any(|item| item.title.contains("Dock")));
    assert_eq!(
        items
            .iter()
            .find(|i| i.title == "Dark Mode")
            .unwrap()
            .subtitle,
        "On"
    );
    assert_eq!(
        items
            .iter()
            .find(|i| i.title == "Output Volume")
            .unwrap()
            .subtitle,
        "25%"
    );
    assert_eq!(
        execute_with(&linux, "direct:dark-mode", "off")
            .unwrap()
            .toast
            .as_deref(),
        Some("Dark Mode off")
    );
    assert_eq!(
        execute_with(&linux, "direct:keep-awake", "on")
            .unwrap()
            .toast
            .as_deref(),
        Some("Keep awake on")
    );
    assert!(
        linux
            .calls
            .borrow()
            .iter()
            .any(|(prog, _)| prog == "systemd-inhibit")
    );
    assert_eq!(
        execute_with(&linux, "direct:keep-awake", "off")
            .unwrap()
            .toast
            .as_deref(),
        Some("Keep awake off")
    );
    assert_eq!(
        GNOME_KEEP_AWAKE_PKILL_PATTERN,
        "^(/[^ ]*/)?systemd-inhibit --what=idle:sleep --who=Spark --why=Keep awake enabled in Spark sleep infinity$"
    );
    assert!(linux.calls.borrow().iter().any(|(prog, args)| {
        prog == "pkill" && args == &["-f", GNOME_KEEP_AWAKE_PKILL_PATTERN]
    }));
}

#[test]
fn windows_builders_parsers_and_execution() {
    assert!(
        AUDIO_PRELUDE.contains(
            "if (e.GetDefaultAudioEndpoint(0, 1, out d) != 0 || d == null) return \"0:0\";"
        )
    );
    assert!(AUDIO_PRELUDE.contains("if (v != null) v.SetMute(m,Guid.Empty);"));
    assert!(AUDIO_PRELUDE.contains("if (v == null) return;v.SetMute(false,Guid.Empty);"));
    assert!(windows_mute_cmd(true).1[3].contains("GetDefaultAudioEndpoint(0, 1, out d) != 0"));
    assert!(windows_volume_cmd("50").unwrap().1[3].contains("if (v == null) return;"));

    let reg_out = "\nHKEY_CURRENT_USER\\Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize\n    AppsUseLightTheme    REG_DWORD    0x0\n";
    assert_eq!(parse_reg_dword(reg_out, "AppsUseLightTheme"), Some(0));
    assert_eq!(parse_winrt_wifi("On\r\n", true), Some(true));
    assert_eq!(parse_winrt_wifi("Off\r\n", true), Some(false));
    assert_eq!(parse_winrt_wifi("", true), None);
    assert_eq!(parse_winrt_wifi("On", false), None);

    let netsh_out = "\nAdmin State    State          Type             Interface Name\n-------------------------------------------------------------------------\nEnabled        Connected      Dedicated        Wi-Fi\n";
    assert_eq!(
        parse_netsh_wifi(netsh_out),
        Some(("Wi-Fi".to_owned(), true))
    );

    let dark_cmds = windows_dark_mode_cmds(true);
    assert_eq!(dark_cmds.len(), 3);
    assert!(dark_cmds[0].1.contains(&"AppsUseLightTheme".to_owned()));
    assert!(dark_cmds[0].1.contains(&"0".to_owned()));
    assert_eq!(dark_cmds[2].0, "powershell");
    assert!(dark_cmds[2].1[3].contains("SendMessageTimeout"));
    assert!(dark_cmds[2].1[3].contains("ImmersiveColorSet"));

    assert_eq!(
        windows_wifi_cmd("Wi-Fi", false).1,
        [
            "interface",
            "set",
            "interface",
            "name=Wi-Fi",
            "admin=disabled"
        ]
    );
    assert!(windows_hidden_files_cmd(true).1.contains(&"1".to_owned()));
    assert!(
        windows_file_extensions_cmd(true)
            .1
            .contains(&"0".to_owned())
    );

    // Primary WinRT Radio path (locale-independent, non-admin).
    let (winrt_get_prog, winrt_get_args) = windows_winrt_wifi_get_cmd();
    assert!(winrt_get_args[3].contains("Windows.Devices.Radios.Radio"));
    let winrt_get_key = format!("{winrt_get_prog} {}", winrt_get_args.join(" "));

    let mut win = host();
    win.os = "windows".into();
    win.replies.insert(
        r"reg query HKCU\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize /v AppsUseLightTheme".into(),
        (0, reg_out.into()),
    );
    win.replies
        .insert(winrt_get_key.clone(), (0, "On\r\n".into()));
    win.replies.insert(
        r"reg query HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced /v HideFileExt".into(),
        (0, "    HideFileExt    REG_DWORD    0x1\n".into()),
    );
    let items = query_with(&win, q(Some("sys"), "")).unwrap();
    assert_eq!(items.len(), 15);
    assert_eq!(
        items
            .iter()
            .find(|i| i.title == "Dark Mode")
            .unwrap()
            .subtitle,
        "On"
    );
    assert_eq!(
        items.iter().find(|i| i.title == "Wi-Fi").unwrap().subtitle,
        "On"
    );
    assert!(!win.calls.borrow().iter().any(|(prog, _)| prog == "netsh"));
    assert_eq!(
        items
            .iter()
            .find(|i| i.title == "Show File Extensions")
            .unwrap()
            .subtitle,
        "Hidden"
    );

    win.calls.borrow_mut().clear();
    assert_eq!(
        execute_with(&win, "direct:dark-mode", "on")
            .unwrap()
            .toast
            .as_deref(),
        Some("Dark Mode on")
    );
    assert!(win.calls.borrow().iter().any(|(prog, args)| {
        prog == "powershell" && args.iter().any(|a| a.contains("ImmersiveColorSet"))
    }));

    win.calls.borrow_mut().clear();
    assert_eq!(
        execute_with(&win, "direct:finder-file-extensions", "on")
            .unwrap()
            .toast
            .as_deref(),
        Some("File extensions shown")
    );
    assert!(win.calls.borrow().iter().any(|(prog, args)| {
        prog == "powershell"
            && args
                .iter()
                .any(|a| a.contains("SHChangeNotify") && a.contains("ShellState"))
    }));

    win.calls.borrow_mut().clear();
    assert_eq!(
        execute_with(&win, "direct:wifi", "off")
            .unwrap()
            .toast
            .as_deref(),
        Some("Wi-Fi off")
    );
    assert!(win.calls.borrow().iter().any(|(prog, args)| {
        prog == "powershell"
            && args
                .iter()
                .any(|a| a.contains("Windows.Devices.Radios.Radio") && a.contains("SetStateAsync"))
    }));
    assert!(!win.calls.borrow().iter().any(|(prog, _)| prog == "netsh"));

    // Fallback to netsh when WinRT Radio fails in both snapshot and apply.
    let (winrt_set_prog, winrt_set_args) = windows_winrt_wifi_set_cmd(false);
    let winrt_set_key = format!("{winrt_set_prog} {}", winrt_set_args.join(" "));
    let mut win_fallback = host();
    win_fallback.os = "windows".into();
    win_fallback
        .replies
        .insert(winrt_get_key, (1, String::new()));
    win_fallback
        .replies
        .insert(winrt_set_key, (1, String::new()));
    win_fallback.replies.insert(
        "netsh interface show interface".into(),
        (0, netsh_out.into()),
    );
    let fallback_items = query_with(&win_fallback, q(Some("sys"), "wifi")).unwrap();
    assert_eq!(fallback_items[0].subtitle, "On");
    assert_eq!(
        execute_with(&win_fallback, "direct:wifi", "off")
            .unwrap()
            .toast
            .as_deref(),
        Some("Wi-Fi off")
    );
    assert!(win_fallback.calls.borrow().iter().any(|(prog, args)| {
        prog == "netsh"
            && args
                == &[
                    "interface",
                    "set",
                    "interface",
                    "name=Wi-Fi",
                    "admin=disabled",
                ]
    }));
}
