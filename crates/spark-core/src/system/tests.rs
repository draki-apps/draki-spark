#[cfg(unix)]
use std::time::Duration;

use super::catalog::COMMANDS;
use super::exec::validate_argv;
#[cfg(unix)]
use super::platform::execute_linux_theme_toggle;
use super::platform::{
    command_argv, linux_argv, linux_plan, macos_argv, macos_plan, windows_argv, windows_plan,
};
use super::*;

#[test]
fn sleep_outranks_sleep_displays_and_keywords_match() {
    let items = search_system_commands("sleep", 10);
    assert!(items.len() >= 2);
    assert_eq!(items[0].title, "Sleep");
    let displays = items
        .iter()
        .find(|item| item.title == "Sleep Displays")
        .unwrap();
    assert!(items[0].score > displays.score);
    match &items[0].primary_action {
        ItemAction::RunSystemCommand { command_id } => assert_eq!(command_id, "sleep"),
        other => panic!("unexpected action {other:?}"),
    }

    let trash = search_system_commands("trash", 5);
    assert_eq!(trash[0].title, "Empty Trash");
    let recycle = search_system_commands("recycle bin", 5);
    assert_eq!(recycle[0].id, "system:emptytrash");
    let display = search_system_commands("display", 5);
    assert!(display.iter().any(|item| item.title == "Sleep Displays"));

    assert_eq!(search_system_commands("锁屏", 5)[0].title, "Lock Screen");
    assert_eq!(search_system_commands("重启", 5)[0].title, "Restart");
    assert_eq!(search_system_commands("重新启动", 5)[0].title, "Restart");
    assert_eq!(
        search_system_commands("清倒废纸篓", 5)[0].title,
        "Empty Trash"
    );
    assert_eq!(
        search_system_commands("清空垃圾桶", 5)[0].title,
        "Empty Trash"
    );
    assert_eq!(
        search_system_commands("清空回收站", 5)[0].title,
        "Empty Trash"
    );
    assert_eq!(search_system_commands("关机", 5)[0].title, "Shutdown");
    assert_eq!(
        search_system_commands("系统设置", 5)[0].title,
        "System Settings"
    );
    assert_eq!(
        search_system_commands("偏好设置", 5)[0].title,
        "System Settings"
    );
    assert_eq!(
        search_system_commands("控制面板", 5)[0].title,
        "System Settings"
    );
    assert_eq!(
        search_system_commands("深色模式", 5)[0].title,
        "Toggle Theme"
    );
    assert_eq!(
        search_system_commands("暗黑模式", 5)[0].title,
        "Toggle Theme"
    );
    assert_eq!(search_system_commands("睡眠", 5)[0].title, "Sleep");
    let surrounded = search_system_commands("请重启电脑", 5);
    assert_eq!(surrounded[0].title, "Restart");
}

#[test]
fn uppercase_exact_id_still_matches_and_limits_apply() {
    let items = search_system_commands("SLEEP", 5);
    assert_eq!(items[0].title, "Sleep");
    assert!(items[0].score >= 20_000);
    assert!(search_system_commands("   ", 5).is_empty());
    assert!(search_system_commands("lock", 0).is_empty());
    assert_eq!(search_system_commands("lock", 1).len(), 1);
    assert_eq!(items[0].kind, ItemKind::SystemCommand);
}

#[test]
fn reload_is_local_and_unknown_commands_fail() {
    assert_eq!(
        execute_system_command(" reload ").unwrap(),
        "Reloading application index"
    );
    assert!(execute_system_command(" Reload ").is_ok());
    assert!(execute_system_command("nope").is_err());
    assert!(execute_system_command("").is_err());
    assert!(execute_system_command("lock\0evil").is_err());
    assert!(execute_system_command("reload\nrm").is_err());
}

#[test]
fn command_tables_cover_macos_windows_and_linux_gnome_with_strict_direct_argv() {
    // macOS
    assert_eq!(macos_argv("sleep"), Some(&["pmset", "sleepnow"][..]));
    assert_eq!(
        macos_argv("sleepdisplays"),
        Some(&["pmset", "displaysleepnow"][..])
    );
    let mac_lock = macos_argv("lock").unwrap().join(" ");
    assert!(mac_lock.contains("keystroke") && mac_lock.contains("control down"));
    assert_eq!(
        macos_argv("emptytrash"),
        Some(
            &[
                "osascript",
                "-e",
                "tell application \"Finder\" to empty trash"
            ][..]
        )
    );
    assert!(macos_argv("restart").unwrap().join(" ").contains("restart"));
    assert!(
        macos_argv("shutdown")
            .unwrap()
            .join(" ")
            .contains("shut down")
    );
    assert_eq!(
        macos_argv("settings"),
        Some(&["open", "x-apple.systempreferences:"][..])
    );
    assert!(
        macos_argv("theme")
            .unwrap()
            .join(" ")
            .contains("dark mode to not dark mode")
    );
    assert!(macos_argv("reload").is_none());

    // Windows
    assert_eq!(
        windows_argv("lock"),
        Some(&["rundll32.exe", "user32.dll,LockWorkStation"][..])
    );
    assert!(
        windows_argv("sleep")
            .unwrap()
            .join(" ")
            .contains("SetSuspendState")
    );
    let win_disp = windows_argv("sleepdisplays").unwrap().join(" ");
    assert!(win_disp.contains("PostMessage") && win_disp.contains("0xf170"));
    assert!(
        windows_argv("emptytrash")
            .unwrap()
            .join(" ")
            .contains("Clear-RecycleBin")
    );
    assert_eq!(
        windows_argv("restart"),
        Some(&["shutdown", "/r", "/t", "0"][..])
    );
    assert_eq!(
        windows_argv("shutdown"),
        Some(&["shutdown", "/s", "/t", "0"][..])
    );
    assert_eq!(
        windows_argv("settings"),
        Some(&["explorer.exe", "ms-settings:"][..])
    );
    let win_theme = windows_argv("theme").unwrap().join(" ");
    assert!(win_theme.contains("Personalize"));
    assert!(win_theme.contains("AppsUseLightTheme"));
    assert!(win_theme.contains("SystemUsesLightTheme"));
    assert!(windows_argv("reload").is_none());

    // Linux (GNOME Wayland + X11) — 100% direct argv, zero `sh -c`
    let linux_lock_argvs = linux_plan("lock").unwrap().all_argvs();
    assert_eq!(linux_lock_argvs[0][0], "gdbus");
    assert!(linux_lock_argvs[0].contains(&"org.gnome.ScreenSaver.Lock"));
    assert_eq!(linux_lock_argvs[1], &["loginctl", "lock-session"]);
    assert_eq!(linux_lock_argvs[2], &["xdg-screensaver", "lock"]);
    assert_eq!(linux_argv("sleep"), Some(&["systemctl", "suspend"][..]));

    let linux_disp_argvs = linux_plan("sleepdisplays").unwrap().all_argvs();
    assert_eq!(linux_disp_argvs[0][0], "gdbus");
    assert!(linux_disp_argvs[0].contains(&"org.gnome.Mutter.DisplayConfig"));
    assert!(linux_disp_argvs[0].contains(&"PowerSaveMode"));
    assert_eq!(linux_disp_argvs[1], &["xset", "dpms", "force", "off"]);

    assert_eq!(
        linux_argv("emptytrash"),
        Some(&["gio", "trash", "--empty"][..])
    );
    assert_eq!(linux_argv("restart"), Some(&["systemctl", "reboot"][..]));
    assert_eq!(linux_argv("shutdown"), Some(&["systemctl", "poweroff"][..]));
    assert_eq!(linux_argv("settings"), Some(&["gnome-control-center"][..]));

    let linux_theme_argvs = linux_plan("theme").unwrap().all_argvs();
    assert_eq!(
        linux_theme_argvs[0],
        &[
            "gsettings",
            "get",
            "org.gnome.desktop.interface",
            "color-scheme"
        ]
    );
    assert_eq!(
        linux_theme_argvs[1],
        &[
            "gsettings",
            "set",
            "org.gnome.desktop.interface",
            "color-scheme",
            "prefer-dark"
        ]
    );
    assert_eq!(
        linux_theme_argvs[2],
        &[
            "gsettings",
            "set",
            "org.gnome.desktop.interface",
            "color-scheme",
            "default"
        ]
    );
    assert!(linux_argv("reload").is_none());

    // Every candidate across all 3 platforms passes strict direct-argv validation (zero shells).
    assert!(command_argv("reload").is_none());
    for command in COMMANDS {
        if command.id == "reload" {
            continue;
        }
        for plan in [
            macos_plan(command.id).expect("macos plan"),
            windows_plan(command.id).expect("windows plan"),
            linux_plan(command.id).expect("linux plan"),
        ] {
            for argv in plan.all_argvs() {
                assert!(
                    validate_argv(argv).is_ok(),
                    "disallowed shell or invalid argv in {}: {argv:?}",
                    command.id
                );
            }
            assert!(!plan.remediation().is_empty());
        }
        assert!(command_argv(command.id).is_some(), "host {}", command.id);
    }
}

#[cfg(unix)]
#[test]
fn linux_gnome_theme_command_toggles_between_prefer_dark_and_default_via_direct_argv() {
    use std::os::unix::fs::PermissionsExt;

    let tmp = tempfile::tempdir().unwrap();
    let state_file = tmp.path().join("scheme.txt");
    std::fs::write(&state_file, "'default'\n").unwrap();

    let mock_gsettings = tmp.path().join("gsettings");
    let script = format!(
        "#!/bin/sh\nif [ \"$1\" = \"get\" ]; then\n  cat \"{}\"\nelif [ \"$1\" = \"set\" ]; then\n  printf \"'%s'\\n\" \"$4\" > \"{}\"\nfi\n",
        state_file.display(),
        state_file.display()
    );
    std::fs::write(&mock_gsettings, script).unwrap();
    let mut perms = std::fs::metadata(&mock_gsettings).unwrap().permissions();
    perms.set_mode(0o755);
    std::fs::set_permissions(&mock_gsettings, perms).unwrap();

    let path_env = format!(
        "{}:{}",
        tmp.path().display(),
        std::env::var("PATH").unwrap_or_default()
    );
    let envs = [("PATH", path_env.as_str())];

    execute_linux_theme_toggle(Duration::from_secs(3), &envs).unwrap();
    assert_eq!(
        std::fs::read_to_string(&state_file).unwrap().trim(),
        "'prefer-dark'"
    );

    execute_linux_theme_toggle(Duration::from_secs(3), &envs).unwrap();
    assert_eq!(
        std::fs::read_to_string(&state_file).unwrap().trim(),
        "'default'"
    );
}

#[test]
fn system_commands_render_bilingual_titles() {
    let lock = COMMANDS.iter().find(|cmd| cmd.id == "lock").unwrap();
    assert_eq!(
        command_item_for_locale(lock, 10, false).title,
        "Lock Screen"
    );
    assert_eq!(command_item_for_locale(lock, 10, true).title, "锁定屏幕");
    for cmd in COMMANDS {
        let en_item = command_item_for_locale(cmd, 10, false);
        let zh_item = command_item_for_locale(cmd, 10, true);
        assert!(!en_item.title.is_empty() && en_item.title != cmd.title_key);
        assert!(!en_item.subtitle.is_empty() && en_item.subtitle != cmd.subtitle_key);
        assert!(!zh_item.title.is_empty() && zh_item.title != cmd.title_key);
        assert!(!zh_item.subtitle.is_empty() && zh_item.subtitle != cmd.subtitle_key);
    }
}
