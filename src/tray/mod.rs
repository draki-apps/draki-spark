//! System tray menu configuration, dynamic `en` / `zh-CN` localization, and
//! poison-tolerant event dispatch for Spark's desktop shell.

#[cfg(test)]
mod tests;

use std::sync::{Arc, Mutex, MutexGuard, OnceLock};

use draki_plugin_tray::{
    TrayConfig, TrayError, TrayEvent, TrayEventListener, TrayIconData, TrayMenuItem, TrayPlugin,
};
use draki_runtime::AppHandle;

use crate::runtime_bridge::{self, NotesOpenTarget};

pub const TRAY_ID: &str = "spark";
pub const TRAY_TOOLTIP: &str = "Spark";

pub const MENU_ID_SHOW: &str = "show";
pub const MENU_ID_CLIPBOARD: &str = "clipboard";
pub const MENU_ID_NOTES: &str = "notes";
pub const MENU_ID_SETTINGS: &str = "settings";
pub const MENU_ID_UPDATES: &str = "updates";
pub const MENU_ID_QUIT: &str = "quit";

const TRAY_ICON_SIZE: u32 = 44;
const TRAY_ICON_RGBA: &[u8] = include_bytes!("../../assets/icons/tray-template.rgba");

static ACTIVE_TRAY_ZH: OnceLock<Mutex<Option<bool>>> = OnceLock::new();

fn tray_locale_state() -> &'static Mutex<Option<bool>> {
    ACTIVE_TRAY_ZH.get_or_init(|| Mutex::new(None))
}

fn lock_poison_safe<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Resolves an incoming locale tag (`"en"`, `"zh-CN"`, `"zh_CN.UTF-8"`, `"\"zh-CN\""`,
/// or `"system"`) to whether the system tray menu should display Simplified Chinese labels.
pub fn resolve_tray_zh_locale(raw_locale: &str) -> bool {
    match spark_core::normalize_locale(raw_locale) {
        "zh-CN" => true,
        "system" => spark_core::normalize_locale(&runtime_bridge::effective_locale()) == "zh-CN",
        _ => false,
    }
}

/// Builds Spark's localized system tray menu (`en` or `zh-CN`), including Quick Notes.
pub fn tray_menu_items(zh: bool) -> Vec<TrayMenuItem> {
    let label = |en: &str, cn: &str| if zh { cn } else { en }.to_string();
    vec![
        TrayMenuItem::Action {
            id: MENU_ID_SHOW.to_string(),
            label: label("Show Spark", "显示 Spark"),
            enabled: true,
        },
        TrayMenuItem::Action {
            id: MENU_ID_CLIPBOARD.to_string(),
            label: label("Clipboard History", "剪贴板历史"),
            enabled: true,
        },
        TrayMenuItem::Action {
            id: MENU_ID_NOTES.to_string(),
            label: label("Quick Notes…", "速记便签…"),
            enabled: true,
        },
        TrayMenuItem::Action {
            id: MENU_ID_SETTINGS.to_string(),
            label: label("Settings…", "设置…"),
            enabled: true,
        },
        TrayMenuItem::Action {
            id: MENU_ID_UPDATES.to_string(),
            label: label("Check for Updates…", "检查更新…"),
            enabled: true,
        },
        TrayMenuItem::Separator,
        TrayMenuItem::Action {
            id: MENU_ID_QUIT.to_string(),
            label: label("Quit", "退出 Spark"),
            enabled: true,
        },
    ]
}

/// Builds a validated [`TrayConfig`] with Spark's template icon and localized menu.
pub fn build_tray_config(zh: bool) -> TrayConfig {
    let mut config = TrayConfig::new(TRAY_ID)
        .with_tooltip(TRAY_TOOLTIP)
        .with_icon_as_template(true)
        .with_show_menu_on_left_click(false)
        .with_menu(tray_menu_items(zh));
    if let Ok(icon) =
        TrayIconData::from_rgba(TRAY_ICON_RGBA.to_vec(), TRAY_ICON_SIZE, TRAY_ICON_SIZE)
    {
        config = config.with_icon(icon);
    }
    config
}

/// Constructs [`TrayPlugin`] wired to [`LauncherTray`] and records initial locale state.
pub fn build_tray_plugin(raw_locale: &str) -> Result<TrayPlugin, TrayError> {
    let zh = resolve_tray_zh_locale(raw_locale);
    let plugin = TrayPlugin::new(build_tray_config(zh))?.with_listener(Arc::new(LauncherTray));
    *lock_poison_safe(tray_locale_state()) = Some(zh);
    Ok(plugin)
}

/// Synchronizes the live OS tray menu when Spark's effective locale changes,
/// skipping redundant native menu rebuilds when the language has not changed.
pub fn sync_tray_menu_locale(handle: &AppHandle, raw_locale: &str) -> bool {
    sync_tray_menu_locale_in(tray_locale_state(), handle, raw_locale)
}

fn sync_tray_menu_locale_in(
    state: &Mutex<Option<bool>>,
    handle: &AppHandle,
    raw_locale: &str,
) -> bool {
    let zh = resolve_tray_zh_locale(raw_locale);
    {
        let guard = lock_poison_safe(state);
        if *guard == Some(zh) {
            return false;
        }
    }
    let Ok(payload) = TrayPlugin::set_menu_event_payload(&tray_menu_items(zh)) else {
        return false;
    };
    if handle
        .emit_plugin_event(
            draki_plugin_tray::PLUGIN_NAME,
            draki_plugin_tray::SET_MENU_COMMAND,
            payload,
        )
        .is_ok()
    {
        *lock_poison_safe(state) = Some(zh);
        true
    } else {
        false
    }
}

/// Dispatches a tray menu item click by normalized ID without panicking.
pub fn dispatch_menu_item_click(raw_id: &str) {
    match raw_id.trim() {
        MENU_ID_SHOW => runtime_bridge::summon_launcher(),
        MENU_ID_CLIPBOARD => runtime_bridge::summon_with_trigger("cb "),
        MENU_ID_NOTES | "quick-notes" => runtime_bridge::open_notes(),
        "notes:new" => runtime_bridge::open_notes_with_target(NotesOpenTarget::NewNote),
        "notes:daily" => runtime_bridge::open_notes_with_target(NotesOpenTarget::DailyToday),
        MENU_ID_SETTINGS | MENU_ID_UPDATES => runtime_bridge::open_settings(),
        MENU_ID_QUIT => {
            if let Some(handle) = runtime_bridge::current_app_handle() {
                let _ = handle.exit();
            }
        }
        _ => {}
    }
}

pub struct LauncherTray;

impl TrayEventListener for LauncherTray {
    fn on_tray_event(&self, event: &TrayEvent) {
        match event {
            TrayEvent::LeftClick | TrayEvent::DoubleClick => runtime_bridge::summon_launcher(),
            TrayEvent::MenuItemClicked { id } => dispatch_menu_item_click(id),
            TrayEvent::RightClick => {}
        }
    }
}
