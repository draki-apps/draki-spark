#![cfg_attr(
    all(
        target_os = "windows",
        not(debug_assertions),
        not(feature = "devtools")
    ),
    windows_subsystem = "windows"
)]
mod allocator;
mod app_icons;
mod autostart;
#[rustfmt::skip]
mod generated;
mod hotkey_backend;
mod plugin_hub;
mod runtime_bridge;
mod session_mode;
mod updater;
mod window_focus;

use std::sync::Arc;

use draki_plugin_clipboard::ClipboardPlugin;
use draki_plugin_global_hotkey::{
    GlobalHotkeyPlugin, HotkeyEvent, HotkeyListener, HotkeyPressState,
};
use draki_plugin_opener::OpenerPlugin;
use draki_plugin_single_instance::{
    SecondInstanceListener, SecondInstancePayload, SingleInstancePlugin,
};
use draki_plugin_tray::{
    TrayConfig, TrayEvent, TrayEventListener, TrayIconData, TrayMenuItem, TrayPlugin,
};
use generated::App;

const TOGGLE_HOTKEY_ID: &str = "toggle-launcher";
const TRAY_ICON_SIZE: u32 = 44;
const TRAY_ICON_RGBA: &[u8] = include_bytes!("../assets/icons/tray-template.rgba");

struct LauncherHotkey;

impl HotkeyListener for LauncherHotkey {
    fn on_hotkey(&self, event: &HotkeyEvent) {
        if event.state != HotkeyPressState::Pressed {
            return;
        }
        if event.id == TOGGLE_HOTKEY_ID {
            runtime_bridge::toggle_launcher();
        } else if let Some(trigger) = runtime_bridge::trigger_for_hotkey_id(&event.id) {
            runtime_bridge::summon_with_trigger(&trigger);
        }
    }
}

struct LauncherTray;

impl TrayEventListener for LauncherTray {
    fn on_tray_event(&self, event: &TrayEvent) {
        match event {
            TrayEvent::LeftClick | TrayEvent::DoubleClick => runtime_bridge::summon_launcher(),
            TrayEvent::MenuItemClicked { id } if id == "show" => runtime_bridge::summon_launcher(),
            TrayEvent::MenuItemClicked { id } if id == "clipboard" => {
                runtime_bridge::summon_with_trigger("cb ")
            }
            TrayEvent::MenuItemClicked { id } if id == "notes" => {
                runtime_bridge::open_notes();
            }
            TrayEvent::MenuItemClicked { id } if id == "settings" || id == "updates" => {
                runtime_bridge::open_settings();
            }
            TrayEvent::MenuItemClicked { id } if id == "quit" => {
                if let Some(handle) = runtime_bridge::current_app_handle() {
                    let _ = handle.exit();
                }
            }
            TrayEvent::RightClick | TrayEvent::MenuItemClicked { .. } => {}
        }
    }
}

struct LauncherSecondInstance;

impl SecondInstanceListener for LauncherSecondInstance {
    fn on_second_instance(&self, _payload: &SecondInstancePayload) {
        runtime_bridge::summon_launcher();
    }
}

fn main() {
    allocator::DesktopAllocator::configure();
    let _runtime = runtime_bridge::install();
    let disable_os_integrations = session_mode::SessionPolicy::from_env().disable_os_integrations;
    let start_hidden = !disable_os_integrations && autostart::should_start_hidden_from_os_args();
    window_focus::set_auto_hide_enabled(!disable_os_integrations);

    let builder = App::builder()
        .app_name("Spark")
        .app_id("dev.draki.spark")
        .exclude_from_switcher(!disable_os_integrations);
    runtime_bridge::install_app_handle(builder.handle());

    let mut builder = builder
        .plugin(OpenerPlugin::system())
        .expect("register opener");

    if let Ok(clipboard) = ClipboardPlugin::system() {
        builder = builder
            .plugin(clipboard)
            .expect("register clipboard plugin");
    }

    if !disable_os_integrations {
        let shortcut = runtime_bridge::safe_startup_hotkey();
        let backend = hotkey_backend::install_global_backend(Arc::new(LauncherHotkey));
        let mut hotkey_plugin = GlobalHotkeyPlugin::with_backend(Arc::clone(&backend) as _)
            .with_conflict_policy(draki_plugin_global_hotkey::ConflictPolicy::WarnAndContinue)
            .with_listener(Arc::new(LauncherHotkey));
        hotkey_backend::stage_boot_hotkey(
            &backend,
            &mut hotkey_plugin,
            TOGGLE_HOTKEY_ID,
            &shortcut,
        );
        for binding in runtime_bridge::enabled_plugin_hotkeys() {
            let hotkey_id = format!("plugin:{}", binding.plugin_id);
            hotkey_backend::stage_boot_hotkey(
                &backend,
                &mut hotkey_plugin,
                &hotkey_id,
                &binding.shortcut,
            );
        }
        builder = builder
            .plugin(hotkey_plugin)
            .expect("register global hotkey plugin");

        let zh = runtime_bridge::effective_locale().eq_ignore_ascii_case("zh-CN");
        let mut tray_config = TrayConfig::new("spark")
            .with_tooltip("Spark")
            .with_icon_as_template(true)
            .with_show_menu_on_left_click(false)
            .with_menu(tray_menu_items(zh));
        if let Ok(icon) =
            TrayIconData::from_rgba(TRAY_ICON_RGBA.to_vec(), TRAY_ICON_SIZE, TRAY_ICON_SIZE)
        {
            tray_config = tray_config.with_icon(icon);
        }
        if let Ok(tray) = TrayPlugin::new(tray_config) {
            builder = builder
                .plugin(tray.with_listener(Arc::new(LauncherTray)))
                .expect("register tray");
        }

        let single_instance = SingleInstancePlugin::new()
            .with_app_id("dev.draki.spark")
            .with_focus_on_second_instance(true)
            .with_listener(Arc::new(LauncherSecondInstance));
        builder = builder
            .plugin(single_instance)
            .expect("register single instance");
    }

    let multi_window = draki_plugin_multi_window::MultiWindowPlugin::with_config(
        draki_plugin_multi_window::MultiWindowConfig::new()
            .with_close_policy(draki_plugin_multi_window::ClosePolicy::KeepAlive),
    )
    .expect("multi-window config");
    let i18n = spark_core::i18n::plugin();

    builder
        .plugin(multi_window)
        .expect("register multi-window")
        .plugin(runtime_bridge::autostart_plugin())
        .expect("register autostart")
        .plugin(runtime_bridge::updater_plugin())
        .expect("register updater")
        .plugin(i18n)
        .expect("register i18n")
        .on_event(move |ctx, event| match event {
            draki_runtime::SystemEvent::WindowFocused { window_id }
                if window_id == draki_runtime::PRIMARY_WINDOW_LABEL =>
            {
                window_focus::on_window_activation(true);
            }
            draki_runtime::SystemEvent::WindowBlurred { window_id }
                if window_id == draki_runtime::PRIMARY_WINDOW_LABEL =>
            {
                window_focus::on_window_activation(false);
            }
            draki_runtime::SystemEvent::PreviewClosed { .. } => {
                window_focus::on_preview_closed();
            }
            draki_runtime::SystemEvent::Plugin(ev)
                if !disable_os_integrations
                    && ev.plugin == "spark-host"
                    && ev.kind == "locale-changed" =>
            {
                let zh = ev.payload.trim().eq_ignore_ascii_case("zh-CN");
                if let Ok(payload) = TrayPlugin::set_menu_event_payload(&tray_menu_items(zh)) {
                    let _ = ctx.handle().emit_plugin_event(
                        draki_plugin_tray::PLUGIN_NAME,
                        draki_plugin_tray::SET_MENU_COMMAND,
                        payload,
                    );
                }
            }
            draki_runtime::SystemEvent::Plugin(ev)
                if !disable_os_integrations
                    && ev.plugin == "spark-host"
                    && ev.kind == "sync-hotkeys" =>
            {
                let _ = hotkey_backend::sync_live_hotkeys_from_runtime();
            }
            _ => {}
        })
        .on_window_ready(move |_ctx, window| {
            if window.window_id() != draki_runtime::PRIMARY_WINDOW_LABEL {
                return Ok(());
            }
            if start_hidden {
                runtime_bridge::hide_launcher();
            } else {
                runtime_bridge::show_launcher();
            }
            Ok(())
        })
        .on_shutdown(|_| {
            hotkey_backend::unregister_all_live();
            runtime_bridge::cancel_runtime();
        })
        .run();
}

fn tray_menu_items(zh: bool) -> Vec<TrayMenuItem> {
    let label = |en: &str, cn: &str| if zh { cn } else { en }.to_string();
    vec![
        TrayMenuItem::Action {
            id: "show".to_string(),
            label: label("Show Spark", "显示 Spark"),
            enabled: true,
        },
        TrayMenuItem::Action {
            id: "clipboard".to_string(),
            label: label("Clipboard History", "剪贴板历史"),
            enabled: true,
        },
        TrayMenuItem::Action {
            id: "notes".to_string(),
            label: label("Quick Notes…", "速记便签…"),
            enabled: true,
        },
        TrayMenuItem::Action {
            id: "settings".to_string(),
            label: label("Settings…", "设置…"),
            enabled: true,
        },
        TrayMenuItem::Action {
            id: "updates".to_string(),
            label: label("Check for Updates…", "检查更新…"),
            enabled: true,
        },
        TrayMenuItem::Separator,
        TrayMenuItem::Action {
            id: "quit".to_string(),
            label: label("Quit", "退出 Spark"),
            enabled: true,
        },
    ]
}

#[cfg(test)]
mod tray_tests {
    use super::*;

    #[test]
    fn tray_menu_switches_between_english_and_chinese() {
        let expect = |items: &[TrayMenuItem], expected: &[Option<(&str, &str)>]| {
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
        };
        expect(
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
        expect(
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
    }

    #[test]
    fn tray_notes_click_dispatches_open_notes_and_ignores_unknown_menu_ids() {
        let _guard = runtime_bridge::launcher_test_guard();
        let _vis = runtime_bridge::LauncherVisibilityGuard::set(true);
        runtime_bridge::stage_notes_open_target(runtime_bridge::NotesOpenTarget::NoteId(
            "stale.md".to_string(),
        ));

        LauncherTray.on_tray_event(&TrayEvent::RightClick);
        LauncherTray.on_tray_event(&TrayEvent::MenuItemClicked {
            id: "unknown-item".to_string(),
        });
        assert!(runtime_bridge::launcher_is_visible());
        assert_eq!(
            runtime_bridge::take_notes_open_target(),
            runtime_bridge::NotesOpenTarget::NoteId("stale.md".to_string())
        );

        runtime_bridge::stage_notes_open_target(runtime_bridge::NotesOpenTarget::DailyToday);
        LauncherTray.on_tray_event(&TrayEvent::MenuItemClicked {
            id: "notes".to_string(),
        });
        assert_eq!(
            runtime_bridge::take_notes_open_target(),
            runtime_bridge::NotesOpenTarget::Default
        );
        let expect_visible =
            session_mode::SessionPolicy::from_env().keep_launcher_open_with_settings;
        assert_eq!(runtime_bridge::launcher_is_visible(), expect_visible);
    }
}
