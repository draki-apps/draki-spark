use std::sync::{Mutex, OnceLock};

fn default_help_title(locale: &str) -> String {
    spark_core::i18n::t_for(locale, "help.indexTitle")
}

#[derive(Debug, Clone)]
struct SettingsNavState {
    active_tab: String,
    return_to_help_index: bool,
    help_title_en: String,
    help_title_zh: String,
}

impl Default for SettingsNavState {
    fn default() -> Self {
        Self {
            active_tab: "general".to_string(),
            return_to_help_index: false,
            help_title_en: default_help_title(spark_core::i18n::DEFAULT_LOCALE),
            help_title_zh: default_help_title(spark_core::i18n::ZH_CN_LOCALE),
        }
    }
}

fn nav_state() -> &'static Mutex<SettingsNavState> {
    static STATE: OnceLock<Mutex<SettingsNavState>> = OnceLock::new();
    STATE.get_or_init(|| Mutex::new(SettingsNavState::default()))
}

pub fn reset_settings_nav() {
    let mut guard = crate::runtime_bridge::lock_mutex(nav_state());
    *guard = SettingsNavState::default();
}

pub fn save_settings_tab(tab: &str) {
    let mut guard = crate::runtime_bridge::lock_mutex(nav_state());
    if !tab.trim().is_empty() {
        guard.active_tab = tab.trim().to_string();
    }
    guard.return_to_help_index = false;
}

pub fn current_settings_tab() -> String {
    let guard = crate::runtime_bridge::lock_mutex(nav_state());
    if guard.active_tab.is_empty() {
        "general".to_string()
    } else {
        guard.active_tab.clone()
    }
}

pub fn save_help_titles(title_en: &str, title_zh: &str) {
    let mut guard = crate::runtime_bridge::lock_mutex(nav_state());
    guard.help_title_en = if title_en.trim().is_empty() {
        default_help_title(spark_core::i18n::DEFAULT_LOCALE)
    } else {
        title_en.trim().to_string()
    };
    guard.help_title_zh = if title_zh.trim().is_empty() {
        default_help_title(spark_core::i18n::ZH_CN_LOCALE)
    } else {
        title_zh.trim().to_string()
    };
}

pub fn current_help_titles() -> (String, String) {
    let guard = crate::runtime_bridge::lock_mutex(nav_state());
    (guard.help_title_en.clone(), guard.help_title_zh.clone())
}

pub fn set_return_to_help_index(flag: bool) {
    let mut guard = crate::runtime_bridge::lock_mutex(nav_state());
    guard.return_to_help_index = flag;
}

pub fn take_return_to_help_index() -> bool {
    let mut guard = crate::runtime_bridge::lock_mutex(nav_state());
    let flag = guard.return_to_help_index;
    guard.return_to_help_index = false;
    flag
}

pub fn navigate_settings(route: &str) {
    if let Some(handle) = crate::runtime_bridge::current_app_handle() {
        let _ = handle.navigate_window("settings", route);
    }
}

pub fn settings_sidebar_counts() -> (usize, usize, usize, usize) {
    (
        super::list_plugins().len(),
        super::list_snippets().len(),
        super::list_quicklinks().len(),
        crate::runtime_bridge::list_marks().len(),
    )
}
