use std::time::Duration;

use spark_core::{ControlChoice, ItemAction, ItemControl, ItemKind, NamedAction};

use super::activate::*;
use super::browse::launcher_test_guard;
use super::launcher::install;
use super::mapping::*;
use super::preview::{quick_look_file, take_quick_look_log};
use super::tests_support::*;
#[test]
fn quick_look_file_ignores_non_files_and_records_real_paths() {
    let _guard = launcher_test_guard();
    let _ = take_quick_look_log();
    assert!(!quick_look_file(""));
    assert!(!quick_look_file("   "));
    let missing_root = TestTemp::new("spark-missing-ql");
    let missing = missing_root.path().join("absent.txt");
    assert!(!quick_look_file(&missing.to_string_lossy()));
    let dir = TestTemp::new("spark-ql-dir");
    assert!(!quick_look_file(&dir.path().to_string_lossy()));
    assert!(take_quick_look_log().is_empty());

    let file = dir.path().join("notes.txt");
    std::fs::write(&file, b"hi").unwrap();
    assert!(quick_look_file(&file.to_string_lossy()));
    let logged = take_quick_look_log();
    assert_eq!(logged.len(), 1);
    assert!(logged[0].ends_with("notes.txt"));
}
#[test]
fn secondary_slot_reentry_guard_is_400ms_per_slot() {
    let _guard = launcher_test_guard();
    reset_secondary_slot_guard();
    let start = std::time::Instant::now();
    assert!(claim_secondary_slot_at(0, start));
    assert!(!claim_secondary_slot_at(
        0,
        start + Duration::from_millis(399)
    ));
    assert!(claim_secondary_slot_at(
        1,
        start + Duration::from_millis(10)
    ));
    assert!(!claim_secondary_slot_at(
        1,
        start + Duration::from_millis(409)
    ));
    assert!(claim_secondary_slot_at(
        1,
        start + Duration::from_millis(410)
    ));
    assert!(claim_secondary_slot_at(
        0,
        start + Duration::from_millis(410)
    ));
    reset_secondary_slot_guard();
}
#[test]
fn open_with_app_argv_uses_open_or_the_binary_and_never_a_shell() {
    let args = |xs: &[&str]| xs.iter().map(|s| (*s).to_string()).collect::<Vec<_>>();
    let env_for = |os: &'static str| AppLaunchEnv {
        os,
        local_app_data: None,
        program_files: None,
        file_exists: |_: &str| false,
        in_path: |_: &str| false,
    };
    let bundle_path = "/System/Applications/Utilities/Terminal.app";
    let host_name = open_with_app_argv("Terminal", "/tmp/notes.txt");
    let host_bundle = open_with_app_argv(bundle_path, "/tmp/notes.txt");
    let host_bin = open_with_app_argv("/usr/local/bin/code", "/tmp/notes.txt");
    for argv in [&host_name, &host_bundle, &host_bin] {
        assert!(
            !matches!(
                argv.program.as_str(),
                "sh" | "/bin/sh" | "/bin/bash" | "cmd" | "cmd.exe" | "powershell" | "pwsh"
            ),
            "unexpected shell program: {}",
            argv.program
        );
    }
    assert_eq!(
        host_bin,
        open_with_app_argv_with(
            "/usr/local/bin/code",
            "/tmp/notes.txt",
            &env_for(std::env::consts::OS)
        )
    );

    let chk = |os: &'static str, app: &str, p: &str, prog: &str, a: &[&str]| {
        let want = OpenWithArgv {
            program: prog.into(),
            args: args(a),
        };
        assert_eq!(open_with_app_argv_with(app, p, &env_for(os)), want);
    };
    let n = "/tmp/notes.txt";
    chk(
        "macos",
        "Terminal",
        n,
        "/usr/bin/open",
        &["-a", "Terminal", "--", n],
    );
    chk(
        "macos",
        "/App/C.APP",
        "-d",
        "/usr/bin/open",
        &["-a", "/App/C.APP", "--", "-d"],
    );
    chk(
        "macos",
        "/usr/local/bin/code",
        n,
        "/usr/local/bin/code",
        &[n],
    );
    for app in ["Terminal", bundle_path, "/usr/local/bin/code"] {
        chk("linux", app, n, app, &["--", n]);
        chk("windows", app, r"C:\tmp\n.txt", app, &[r"C:\tmp\n.txt"]);
    }
}
#[test]
fn open_with_app_resolves_cross_platform_editor_display_names_and_separators() {
    let win_installed = AppLaunchEnv {
        os: "windows",
        local_app_data: Some("C:/AppData/Local/"),
        program_files: Some(r"C:\Program Files\"),
        file_exists: |p: &str| {
            matches!(
                p,
                "C:/AppData/Local/Programs/Microsoft VS Code/Code.exe"
                    | "C:/AppData/Local/Programs/cursor/Cursor.exe"
                    | r"C:\Program Files\Windsurf\Windsurf.exe"
                    | "C:/AppData/Local/Programs/Zed/Zed.exe"
                    | r"C:\Program Files\JetBrains\IntelliJ IDEA\bin\idea64.exe"
            )
        },
        in_path: |_: &str| false,
    };
    for (display, expected) in [
        (
            "  visual studio code  ",
            "C:/AppData/Local/Programs/Microsoft VS Code/Code.exe",
        ),
        ("Cursor", "C:/AppData/Local/Programs/cursor/Cursor.exe"),
        ("Windsurf", r"C:\Program Files\Windsurf\Windsurf.exe"),
        ("Zed", "C:/AppData/Local/Programs/Zed/Zed.exe"),
        (
            "IntelliJ IDEA",
            r"C:\Program Files\JetBrains\IntelliJ IDEA\bin\idea64.exe",
        ),
    ] {
        let got = open_with_app_argv_with(display, r"C:\work\spark", &win_installed);
        assert_eq!(got.program, expected);
        assert_eq!(got.args, vec![r"C:\work\spark".to_string()]);
    }

    let mk_env = |os: &'static str, in_path: fn(&str) -> bool| AppLaunchEnv {
        os,
        local_app_data: None,
        program_files: None,
        file_exists: |_: &str| false,
        in_path,
    };
    let win_in_path = mk_env("windows", |b| matches!(b, "Code.exe" | "idea64.exe"));
    assert_eq!(
        open_with_app_argv_with("Visual Studio Code", "p", &win_in_path).program,
        "Code.exe"
    );
    assert_eq!(
        open_with_app_argv_with("IntelliJ IDEA", "p", &win_in_path).program,
        "idea64.exe"
    );

    let win_fb = mk_env("windows", |_| false);
    for (display, expected_cmd) in [
        ("Visual Studio Code", "code.cmd"),
        ("Cursor", "cursor.cmd"),
        ("Windsurf", "Windsurf.exe"),
        ("Zed", "Zed.exe"),
        ("IntelliJ IDEA", "idea.cmd"),
    ] {
        assert_eq!(
            open_with_app_argv_with(display, r"C:\work\repo", &win_fb).program,
            expected_cmd
        );
    }

    let linux_zeditor = mk_env("linux", |b| b == "zeditor");
    for (display, expected_bin) in [
        ("Visual Studio Code", "code"),
        ("Cursor", "cursor"),
        ("Windsurf", "windsurf"),
        ("Zed", "zeditor"),
        ("IntelliJ IDEA", "idea"),
    ] {
        let got = open_with_app_argv_with(display, "-leading-dash-dir", &linux_zeditor);
        assert_eq!(
            (got.program.as_str(), &got.args[..]),
            (expected_bin, &["--".into(), "-leading-dash-dir".into()][..])
        );
    }
    let linux_zed = mk_env("linux", |b| b == "zed" || b == "zeditor");
    assert_eq!(
        open_with_app_argv_with("Zed", "/work/spark", &linux_zed).program,
        "zed"
    );
    for (bad_app, bad_path) in [
        ("", "/work/spark"),
        ("   ", "/work/spark"),
        ("Visual Studio Code", "   "),
    ] {
        let err = open_with_app(bad_app, bad_path).expect_err("blank app or path must fail");
        assert!(err.to_string().contains("missing app or path"), "{err}");
    }
}
#[test]
fn should_resolve_item_icon_includes_settings_panels_apps_and_bundles() {
    for (kind, path) in [
        ("app", "/usr/share/applications/firefox.desktop"),
        (
            "setting",
            "/usr/share/applications/gnome-wifi-panel.desktop",
        ),
        (
            "setting",
            r"C:\ProgramData\Microsoft\Windows\Start Menu\Control Panel.lnk",
        ),
        ("file", "/Applications/Chess.APP"),
    ] {
        assert!(should_resolve_item_icon(kind, path), "({kind}, {path})");
    }
    for (kind, path) in [
        ("app", ""),
        ("setting", ""),
        ("file", "/tmp/notes.txt"),
        ("file", "x"),
        ("file", "🎉a"),
    ] {
        assert!(!should_resolve_item_icon(kind, path), "({kind}, {path})");
    }
}
#[test]
fn copy_toasts_follow_the_named_secondary_id() {
    assert_eq!(
        copy_toast(Some("copy-path"), "~/notes", false),
        "Copied path: ~/notes"
    );
    assert_eq!(
        copy_toast(Some("copy-absolute-path"), "/tmp/notes", true),
        "Copied absolute path: /tmp/notes"
    );
    assert_eq!(
        copy_toast(Some("copy-name"), "notes.txt", false),
        "Copied filename: notes.txt"
    );
    assert_eq!(copy_toast(None, "4", false), "Copied");
    assert_eq!(
        copy_toast(None, "/tmp/notes", true),
        "Copied path: /tmp/notes"
    );
}
#[test]
fn secondary_projection_keeps_five_slots_and_flattens_choices() {
    let actions = (0..6)
        .map(|index| NamedAction {
            id: format!("slot-{index}"),
            label: format!("Action {index}"),
            shortcut_hint: String::new(),
            icon_key: None,
            action: ItemAction::CopyText {
                text: index.to_string(),
            },
        })
        .collect();
    let mut row = item(
        ItemKind::SystemSetting,
        ItemAction::CopyText {
            text: "primary".to_string(),
        },
        actions,
        None,
    );
    row.control = Some(ItemControl::Choices {
        selected: "bottom".to_string(),
        options: vec![ControlChoice {
            value: "bottom".to_string(),
            label: "Bottom".to_string(),
            action: ItemAction::CopyText {
                text: "bottom".to_string(),
            },
        }],
    });
    let mapped = map_item(row);
    assert_eq!(mapped.secondary_actions.len(), 5);
    assert_eq!(mapped.secondary_actions[0].tooltip, "Action 0 · ⌥1");
    assert_eq!(mapped.secondary_actions[4].tooltip, "Action 4 · ⌥5");
    assert_eq!(mapped.control_kind, "choices");
    assert_eq!(mapped.control_value, "bottom");
    assert_eq!(mapped.control_options[0].label, "Bottom");
    assert!(!mapped.control_checked);
}
#[test]
fn dock_and_finder_actions_are_the_only_focus_guards() {
    assert!(restarts_dock_or_finder(
        "os-system",
        "direct:dock-autohide",
        "ignored"
    ));
    assert!(restarts_dock_or_finder(
        "os-system",
        "direct:finder-desktop",
        ""
    ));
    assert!(restarts_dock_or_finder(
        "os-system",
        "apply",
        "dock position"
    ));
    assert!(restarts_dock_or_finder(
        "os-system",
        "apply",
        "finder hidden"
    ));
    assert!(!restarts_dock_or_finder(
        "os-system",
        "direct:dark-mode",
        "appearance"
    ));
    assert!(!restarts_dock_or_finder(
        "snippets",
        "direct:dock-autohide",
        "dock"
    ));
}
#[test]
fn activate_secondary_reentry_swallows_the_same_slot() {
    let _guard = launcher_test_guard();
    reset_secondary_slot_guard();
    let runtime = install();
    let row = item(
        ItemKind::File,
        ItemAction::OpenPath {
            path: "/tmp/notes.txt".to_string(),
        },
        vec![
            NamedAction {
                id: "copy-name".to_string(),
                label: "Copy Name".to_string(),
                shortcut_hint: String::new(),
                icon_key: Some("filename".to_string()),
                action: ItemAction::CopyText {
                    text: "notes.txt".to_string(),
                },
            },
            NamedAction {
                id: "copy-path".to_string(),
                label: "Copy Path".to_string(),
                shortcut_hint: String::new(),
                icon_key: Some("copy".to_string()),
                action: ItemAction::CopyText {
                    text: "~/notes.txt".to_string(),
                },
            },
        ],
        Some("/tmp/notes.txt"),
    );
    seed_latest(&runtime, "", vec![row]);
    let first = runtime
        .tokio
        .block_on(activate_secondary_async("id".to_string(), 0));
    let repeat = runtime
        .tokio
        .block_on(activate_secondary_async("id".to_string(), 0));
    assert!(
        first.toast.starts_with("Copied filename:"),
        "{}",
        first.toast
    );
    assert!(repeat.toast.is_empty(), "{}", repeat.toast);
    reset_secondary_slot_guard();
    let other = runtime
        .tokio
        .block_on(activate_secondary_async("id".to_string(), 1));
    assert!(other.toast.starts_with("Copied path:"), "{}", other.toast);
    reset_secondary_slot_guard();
}
