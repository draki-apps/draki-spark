use std::sync::Mutex;

use draki_plugin_tray::{
    PLUGIN_NAME, SET_MENU_COMMAND, TrayEvent, TrayEventListener, TrayMenuItem,
};
use draki_runtime::{AppCommand, AppLifecycle, EngineKind, TargetPlatform};

use super::*;
use crate::session_mode::SessionPolicy;

fn assert_menu_layout(items: &[TrayMenuItem], expected: &[Option<(&str, &str)>]) {
    assert_eq!(items.len(), expected.len());
    for (actual, want) in items.iter().zip(expected) {
        match (actual, want) {
            (
                TrayMenuItem::Action {
                    id,
                    label,
                    enabled: true,
                },
                Some((want_id, want_label)),
            ) => {
                assert_eq!(id, want_id);
                assert_eq!(label, want_label);
            }
            (TrayMenuItem::Separator, None) => {}
            other => panic!("unexpected tray item: {other:?}"),
        }
    }
}

#[test]
fn tray_menu_switches_between_english_and_chinese_and_validates_config() {
    assert_menu_layout(
        &tray_menu_items(false),
        &[
            Some(("show", "Show Spark")),
            Some(("clipboard", "Clipboard History")),
            Some(("notes", "Quick Notes…")),
            Some(("settings", "Settings…")),
            Some(("updates", "Check for Updates…")),
            None,
            Some(("quit", "Quit")),
        ],
    );
    assert_menu_layout(
        &tray_menu_items(true),
        &[
            Some(("show", "显示 Spark")),
            Some(("clipboard", "剪贴板历史")),
            Some(("notes", "速记便签…")),
            Some(("settings", "设置…")),
            Some(("updates", "检查更新…")),
            None,
            Some(("quit", "退出 Spark")),
        ],
    );

    let cfg = build_tray_config(false);
    assert_eq!(cfg.id, TRAY_ID);
    assert_eq!(cfg.tooltip.as_deref(), Some(TRAY_TOOLTIP));
    assert!(cfg.icon_as_template);
    assert!(!cfg.show_menu_on_left_click);
    assert!(cfg.icon.is_some());
    assert!(cfg.validate().is_ok());
}

#[test]
fn tray_locale_resolution_and_poison_safe_menu_sync_deduplicate_updates() {
    assert!(resolve_tray_zh_locale("zh-CN"));
    assert!(resolve_tray_zh_locale("zh_CN.UTF-8"));
    assert!(resolve_tray_zh_locale("\"zh-Hans\""));
    assert!(!resolve_tray_zh_locale("en"));
    assert!(!resolve_tray_zh_locale("en_US.UTF-8"));
    assert!(!resolve_tray_zh_locale("fr-FR"));

    let state = Mutex::new(None);
    // Deliberately poison the locale tracking mutex to verify recovery without panicking.
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _guard = state.lock().unwrap();
        panic!("simulate tray locale lock poison");
    }));
    assert!(state.is_poisoned());

    let lifecycle = AppLifecycle::with_target_and_capacity(
        "Spark",
        "dev.draki.spark",
        EngineKind::Gpui,
        TargetPlatform::Macos,
        16,
    );
    let rx = lifecycle.command_receiver();
    let handle = lifecycle.handle();

    assert!(sync_tray_menu_locale_in(&state, &handle, "zh_CN.UTF-8"));
    // Duplicate locale notification is suppressed to avoid redundant OS menu rebuilds.
    assert!(!sync_tray_menu_locale_in(&state, &handle, "zh-CN"));
    assert!(sync_tray_menu_locale_in(&state, &handle, "en"));
    assert!(!sync_tray_menu_locale_in(&state, &handle, "en-US"));

    let first = rx.try_recv().expect("zh-CN set-menu command emitted");
    match first {
        AppCommand::Plugin(ev) => {
            assert_eq!(ev.plugin, PLUGIN_NAME);
            assert_eq!(ev.kind, SET_MENU_COMMAND);
            let parsed: Vec<TrayMenuItem> = serde_json::from_str(&ev.payload).expect("menu json");
            assert_eq!(parsed, tray_menu_items(true));
        }
        other => panic!("expected set-menu PluginEvent, got {other:?}"),
    }

    let second = rx.try_recv().expect("en set-menu command emitted");
    match second {
        AppCommand::Plugin(ev) => {
            assert_eq!(ev.plugin, PLUGIN_NAME);
            assert_eq!(ev.kind, SET_MENU_COMMAND);
            let parsed: Vec<TrayMenuItem> = serde_json::from_str(&ev.payload).expect("menu json");
            assert_eq!(parsed, tray_menu_items(false));
        }
        other => panic!("expected set-menu PluginEvent, got {other:?}"),
    }
    assert!(rx.try_recv().is_err());
}

#[test]
fn tray_notes_click_dispatches_open_notes_variants_and_ignores_unknown_menu_ids() {
    let _guard = runtime_bridge::launcher_test_guard();
    let _vis = runtime_bridge::LauncherVisibilityGuard::set(true);
    runtime_bridge::stage_notes_open_target(NotesOpenTarget::NoteId("stale.md".to_string()));

    LauncherTray.on_tray_event(&TrayEvent::RightClick);
    LauncherTray.on_tray_event(&TrayEvent::MenuItemClicked {
        id: "unknown-item".to_string(),
    });
    LauncherTray.on_tray_event(&TrayEvent::MenuItemClicked {
        id: "   ".to_string(),
    });
    assert!(runtime_bridge::launcher_is_visible());
    assert_eq!(
        runtime_bridge::take_notes_open_target(),
        NotesOpenTarget::NoteId("stale.md".to_string())
    );

    // Primary `"notes"` menu item opens Quick Notes with Default target (trimmed whitespace ok).
    runtime_bridge::stage_notes_open_target(NotesOpenTarget::DailyToday);
    LauncherTray.on_tray_event(&TrayEvent::MenuItemClicked {
        id: " notes ".to_string(),
    });
    assert_eq!(
        runtime_bridge::take_notes_open_target(),
        NotesOpenTarget::Default
    );
    let expect_visible = SessionPolicy::from_env().keep_launcher_open_with_settings;
    assert_eq!(runtime_bridge::launcher_is_visible(), expect_visible);

    // Direct Quick Notes target variants (`notes:new`, `notes:daily`) also route cleanly.
    LauncherTray.on_tray_event(&TrayEvent::MenuItemClicked {
        id: "notes:new".to_string(),
    });
    assert_eq!(
        runtime_bridge::take_notes_open_target(),
        NotesOpenTarget::NewNote
    );

    LauncherTray.on_tray_event(&TrayEvent::MenuItemClicked {
        id: "notes:daily".to_string(),
    });
    assert_eq!(
        runtime_bridge::take_notes_open_target(),
        NotesOpenTarget::DailyToday
    );

    // LeftClick and `"show"` menu click summon the launcher back to visible.
    let _hidden = runtime_bridge::LauncherVisibilityGuard::set(false);
    LauncherTray.on_tray_event(&TrayEvent::LeftClick);
    assert!(runtime_bridge::launcher_is_visible());

    let _hidden_again = runtime_bridge::LauncherVisibilityGuard::set(false);
    LauncherTray.on_tray_event(&TrayEvent::MenuItemClicked {
        id: "show".to_string(),
    });
    assert!(runtime_bridge::launcher_is_visible());
}
