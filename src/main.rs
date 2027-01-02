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
mod tray;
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
use generated::App;

pub(crate) const TOGGLE_HOTKEY_ID: &str = "toggle-launcher";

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

        let initial_locale = runtime_bridge::effective_locale();
        if let Ok(tray_plugin) = tray::build_tray_plugin(&initial_locale) {
            builder = match builder.plugin_if_supported(tray_plugin) {
                Ok(next) => next,
                Err(err) => {
                    eprintln!("spark: system tray registration failed: {err}");
                    return;
                }
            };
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
                let _ = tray::sync_tray_menu_locale(ctx.handle(), &ev.payload);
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
