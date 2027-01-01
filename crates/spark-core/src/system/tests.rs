use super::catalog::COMMANDS;
use super::platform::{command_argv, linux_argv, macos_argv};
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
}

#[test]
fn command_tables_cover_macos_and_linux_without_spawning() {
    assert_eq!(macos_argv("sleep"), Some(&["pmset", "sleepnow"][..]));
    assert_eq!(
        macos_argv("sleepdisplays"),
        Some(&["pmset", "displaysleepnow"][..])
    );
    let lock = macos_argv("lock").unwrap().join(" ");
    assert!(lock.contains("keystroke"));
    assert!(lock.contains("control down"));
    assert!(lock.contains("command down"));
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

    assert_eq!(linux_argv("lock"), Some(&["xdg-screensaver", "lock"][..]));
    assert_eq!(linux_argv("sleep"), Some(&["systemctl", "suspend"][..]));
    assert_eq!(
        linux_argv("sleepdisplays"),
        Some(&["xset", "dpms", "force", "off"][..])
    );
    assert_eq!(
        linux_argv("emptytrash"),
        Some(&["gio", "trash", "--empty"][..])
    );
    assert_eq!(linux_argv("restart"), Some(&["systemctl", "reboot"][..]));
    assert_eq!(linux_argv("shutdown"), Some(&["systemctl", "poweroff"][..]));
    assert_eq!(
        linux_argv("settings"),
        Some(&["xdg-open", "settings://"][..])
    );
    assert_eq!(
        linux_argv("theme"),
        Some(
            &[
                "gsettings",
                "set",
                "org.gnome.desktop.interface",
                "color-scheme",
                "prefer-dark",
            ][..]
        )
    );
    assert!(linux_argv("reload").is_none());
    assert!(command_argv("reload").is_none());
    for command in COMMANDS {
        if command.id == "reload" {
            continue;
        }
        assert!(macos_argv(command.id).is_some(), "{}", command.id);
        assert!(linux_argv(command.id).is_some(), "{}", command.id);
    }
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
        assert!(!cmd.title_zh.is_empty());
        assert!(!cmd.subtitle_zh.is_empty());
    }
}
