mod app_icons;
mod generated;
mod plugin_hub;
mod results_scroll;
mod runtime_bridge;
#[allow(dead_code)]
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
    let _runtime = runtime_bridge::install();
    let disable_os_integrations =
        std::env::var("SPARK_HEADLESS_TEST").is_ok() || std::env::var("DRAKI_DEVTOOLS").is_ok();
    window_focus::set_auto_hide_enabled(!disable_os_integrations);
    window_focus::set_exclude_from_switcher(!disable_os_integrations);

    let builder = App::builder().app_name("Spark").app_id("dev.draki.spark");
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
        let mut hotkey_plugin = GlobalHotkeyPlugin::new().with_listener(Arc::new(LauncherHotkey));
        if let Err(err) = hotkey_plugin.register(TOGGLE_HOTKEY_ID, &shortcut) {
            eprintln!("spark: global hotkey `{shortcut}` was not registered: {err}");
        }
        for binding in runtime_bridge::enabled_plugin_hotkeys() {
            let hotkey_id = format!("plugin:{}", binding.plugin_id);
            if let Err(err) = hotkey_plugin.register(&hotkey_id, &binding.shortcut) {
                eprintln!(
                    "spark: plugin hotkey `{}` ({}) skipped: {err}",
                    binding.shortcut, binding.plugin_id
                );
            }
        }
        builder = builder
            .plugin(hotkey_plugin)
            .expect("register global hotkey plugin");

        let mut tray_config = TrayConfig::new("spark")
            .with_tooltip("Spark")
            .with_icon_as_template(true)
            .with_show_menu_on_left_click(false)
            .with_menu(vec![
                TrayMenuItem::Action {
                    id: "show".to_string(),
                    label: "Show Spark".to_string(),
                    enabled: true,
                },
                TrayMenuItem::Action {
                    id: "clipboard".to_string(),
                    label: "Clipboard History".to_string(),
                    enabled: true,
                },
                TrayMenuItem::Separator,
                TrayMenuItem::Action {
                    id: "quit".to_string(),
                    label: "Quit".to_string(),
                    enabled: true,
                },
            ]);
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

    builder
        .on_window_ready(|_ctx, window| {
            draki_gpui_core::set_scroll_handle_observer(results_scroll::observe_id);
            window_focus::watch_window(window);
            runtime_bridge::show_launcher();
            Ok(())
        })
        .on_shutdown(|_| runtime_bridge::cancel_runtime())
        .run();
}
