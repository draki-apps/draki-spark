use std::collections::BTreeMap;
use std::sync::Arc;

use spark_core::bdd_fixture::{
    BddFixture, BddFixtureRuntime, FixtureMenuItem, FixtureWindow, RecordedAction,
    with_test_fixture, with_test_fixture_async,
};

use crate::{
    AxCallError, AxRect, WindowPreset, apply_window_preset, apply_window_preset_async,
    collect_app_menu_bar, collect_app_menu_bar_async, focus_window, focus_window_async,
    invoke_menu_path, invoke_menu_path_async, list_displays, list_windows, list_windows_async,
    set_window_frame,
};

fn sample_fixture() -> BddFixture {
    BddFixture {
        ax_windows: Some(vec![
            FixtureWindow {
                window_id: 101,
                pid: 500,
                app_name: "Editor".to_owned(),
                bundle_id: "org.example.editor".to_owned(),
                title: "main.rs".to_owned(),
                minimized: false,
                focused: true,
            },
            FixtureWindow {
                window_id: 202,
                pid: 600,
                app_name: "Browser".to_owned(),
                bundle_id: "org.example.browser".to_owned(),
                title: "Docs".to_owned(),
                minimized: true,
                focused: false,
            },
        ]),
        ax_menus: Some(vec![
            FixtureMenuItem {
                path: vec!["File".to_owned(), "New Tab".to_owned()],
                shortcut: Some("⌘T".to_owned()),
                enabled: true,
            },
            FixtureMenuItem {
                path: vec!["Edit".to_owned(), "Find".to_owned(), "Find Next".to_owned()],
                shortcut: Some("Cmd+Shift+G".to_owned()),
                enabled: true,
            },
            FixtureMenuItem {
                path: vec!["Edit".to_owned(), "Quick Action".to_owned()],
                shortcut: Some("Ctrl+Opt+K".to_owned()),
                enabled: true,
            },
            FixtureMenuItem {
                path: vec!["File".to_owned(), "Disabled Item".to_owned()],
                shortcut: None,
                enabled: false,
            },
        ]),
        ..BddFixture::default()
    }
}

#[tokio::test]
async fn bdd_fixture_windows_presets_and_menus_work_on_every_os() {
    let runtime = Arc::new(BddFixtureRuntime::new(sample_fixture()));

    with_test_fixture_async(Arc::clone(&runtime), async {
        let windows = list_windows_async().await.unwrap();
        assert_eq!(windows.len(), 2);
        assert_eq!(windows[0].window_id, 101);
        assert_eq!(windows[1].window_id, 202);
        assert!(windows[1].minimized);

        let focused = focus_window_async(600, "Docs".to_owned(), 202)
            .await
            .unwrap();
        assert_eq!(focused, "Docs");
        let after_focus = list_windows().unwrap();
        assert!(!after_focus[1].minimized);

        let displays = list_displays().unwrap();
        assert_eq!(displays.len(), 1);
        assert_eq!(
            displays[0].visible_ax,
            AxRect {
                x: 0.0,
                y: 25.0,
                width: 1920.0,
                height: 1055.0,
            }
        );

        let left = apply_window_preset_async(500, WindowPreset::LeftHalf)
            .await
            .unwrap();
        assert_eq!(
            left,
            AxRect {
                x: 0.0,
                y: 25.0,
                width: 960.0,
                height: 1055.0,
            }
        );

        let restored = apply_window_preset(500, WindowPreset::Restore).unwrap();
        assert_eq!(
            restored,
            AxRect {
                x: 100.0,
                y: 100.0,
                width: 960.0,
                height: 640.0,
            }
        );

        set_window_frame(
            500,
            AxRect {
                x: 10.0,
                y: 30.0,
                width: 800.0,
                height: 600.0,
            },
        )
        .unwrap();
        assert_eq!(
            runtime.ax_window_frame(500),
            Some([10.0, 30.0, 800.0, 600.0])
        );

        let menu = collect_app_menu_bar_async(500).await.unwrap();
        assert_eq!(menu.root.role, "AXMenuBar");
        assert_eq!(menu.root.children.len(), 2);
        assert_eq!(menu.root.children[0].title, "File");
        assert_eq!(menu.root.children[0].children[0].title, "New Tab");
        assert_eq!(menu.root.children[0].children[0].cmd_char, "T");
        assert_eq!(menu.root.children[0].children[0].cmd_modifiers, 0);
        assert_eq!(menu.root.children[1].children[0].children[0].cmd_char, "G");
        assert_eq!(
            menu.root.children[1].children[0].children[0].cmd_modifiers,
            1
        );
        // Ctrl (4) + Opt (2) + no-Cmd (8) = 14.
        assert_eq!(menu.root.children[1].children[1].title, "Quick Action");
        assert_eq!(menu.root.children[1].children[1].cmd_char, "K");
        assert_eq!(
            menu.root.children[1].children[1].cmd_modifiers,
            (1 << 3) | 4 | 2
        );

        let invoked = invoke_menu_path_async(500, vec![0, 0]).await.unwrap();
        assert_eq!(invoked, "New Tab");

        let disabled_err = invoke_menu_path(500, &[0, 1]).unwrap_err();
        assert!(matches!(disabled_err, AxCallError::Failed(msg) if msg.contains("disabled")));
    })
    .await;

    assert_eq!(
        runtime.recorded_actions(),
        vec![
            RecordedAction::FocusWindow {
                pid: 600,
                window_id: 202,
                title: "Docs".to_owned(),
            },
            RecordedAction::ApplyWindowPreset {
                pid: 500,
                preset: "left-half".to_owned(),
                x: 0,
                y: 25,
                width: 960,
                height: 1055,
            },
            RecordedAction::ApplyWindowPreset {
                pid: 500,
                preset: "restore".to_owned(),
                x: 100,
                y: 100,
                width: 960,
                height: 640,
            },
            RecordedAction::SetWindowFrame {
                pid: 500,
                x: 10,
                y: 30,
                width: 800,
                height: 600,
            },
            RecordedAction::InvokeMenu {
                pid: 500,
                index_path: vec![0, 0],
                title_path: vec!["File".to_owned(), "New Tab".to_owned()],
            },
        ]
    );
}

#[test]
fn bdd_fixture_denied_accessibility_returns_untrusted_and_keeps_displays() {
    let mut perms = BTreeMap::new();
    perms.insert("accessibility".to_owned(), "missing".to_owned());
    let mut fixture = sample_fixture();
    fixture.os_permissions = Some(perms);

    with_test_fixture(fixture, || {
        assert_eq!(list_windows().unwrap_err(), AxCallError::Untrusted);
        assert_eq!(
            focus_window(500, "main.rs", 101).unwrap_err(),
            AxCallError::Untrusted
        );
        assert_eq!(
            apply_window_preset(500, WindowPreset::Center).unwrap_err(),
            AxCallError::Untrusted
        );
        assert_eq!(
            set_window_frame(
                500,
                AxRect {
                    x: 0.0,
                    y: 25.0,
                    width: 600.0,
                    height: 400.0,
                }
            )
            .unwrap_err(),
            AxCallError::Untrusted
        );
        assert!(list_displays().is_ok());
        assert_eq!(
            collect_app_menu_bar(500).unwrap_err(),
            AxCallError::Untrusted
        );
        assert_eq!(
            invoke_menu_path(500, &[0, 0]).unwrap_err(),
            AxCallError::Untrusted
        );
    });
}

#[test]
fn bdd_fixture_rejects_bad_frames_unknown_pid_missing_restore_and_oob_menu() {
    let runtime = Arc::new(BddFixtureRuntime::new(sample_fixture()));

    with_test_fixture(Arc::clone(&runtime), || {
        let restore_err = apply_window_preset(500, WindowPreset::Restore).unwrap_err();
        assert!(
            matches!(restore_err, AxCallError::Failed(msg) if msg.contains("No saved window frame"))
        );

        let zero_w = set_window_frame(
            500,
            AxRect {
                x: 0.0,
                y: 25.0,
                width: 0.0,
                height: 400.0,
            },
        )
        .unwrap_err();
        assert!(matches!(zero_w, AxCallError::Failed(msg) if msg.contains("invalid window frame")));

        let nan_rect = set_window_frame(
            500,
            AxRect {
                x: f64::NAN,
                y: 25.0,
                width: 400.0,
                height: 400.0,
            },
        )
        .unwrap_err();
        assert!(
            matches!(nan_rect, AxCallError::Failed(msg) if msg.contains("invalid window frame"))
        );

        assert!(matches!(
            apply_window_preset(9999, WindowPreset::LeftHalf).unwrap_err(),
            AxCallError::Failed(_)
        ));
        assert!(matches!(
            set_window_frame(
                9999,
                AxRect {
                    x: 0.0,
                    y: 25.0,
                    width: 400.0,
                    height: 300.0,
                }
            )
            .unwrap_err(),
            AxCallError::Failed(_)
        ));
        assert!(matches!(
            focus_window(9999, "Ghost", 999).unwrap_err(),
            AxCallError::Failed(_)
        ));

        let oob = invoke_menu_path(500, &[9, 0]).unwrap_err();
        assert!(matches!(oob, AxCallError::Failed(msg) if msg.contains("no longer available")));
    });

    assert!(runtime.recorded_actions().is_empty());
}
