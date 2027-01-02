use draki_contract::{draki_actions, draki_model};

#[path = "../../src/settings_state/mod.rs"]
mod settings_state;

#[derive(Debug, Clone, Default)]
pub struct PluginDisplay {
    pub id: String,
    pub name: String,
    pub trigger: String,
    pub description: String,
    pub domains: String,
    pub permissions: String,
    pub category: String,
    pub enabled: bool,
}

#[derive(Debug, Clone, Default)]
pub struct PluginHotkeyDisplay {
    pub plugin_id: String,
    pub label: String,
    pub trigger: String,
    pub shortcut: String,
    pub enabled: bool,
}

#[derive(Debug, Clone, Default)]
pub struct BrowserSourceDisplay {
    pub id: String,
    pub name: String,
    pub enabled: bool,
}

#[derive(Debug, Clone, Default)]
pub struct SnippetDisplay {
    pub id: String,
    pub name: String,
    pub keywords: Vec<String>,
    pub keywords_text: String,
    pub body: String,
    pub body_preview: String,
}

#[derive(Debug, Clone, Default)]
pub struct SnippetSourceDisplay {
    pub id: String,
    pub label: String,
    pub path: String,
    pub file_count: usize,
}

#[derive(Debug, Clone, Default)]
pub struct QuicklinkDisplay {
    pub id: String,
    pub name: String,
    pub keyword: String,
    pub url_template: String,
}

#[derive(Debug, Clone, Default)]
pub struct MarkDisplay {
    pub slot: String,
    pub label: String,
    pub kind: String,
    pub target: String,
}

#[derive(Debug, Clone, Default)]
pub struct OsPermissionDisplay {
    pub id: String,
    pub title_en: String,
    pub title_zh: String,
    pub description_en: String,
    pub description_zh: String,
    pub features_en: String,
    pub features_zh: String,
    pub status: String,
}

#[draki_model]
#[derive(Debug)]
pub struct State {
    pub theme_pref: String,
    pub locale_pref: String,
    pub effective_locale: String,
    pub launch_at_login: bool,
    pub autostart_error: String,
    pub vim_mode: bool,
    pub query_history_enabled: bool,
    pub query_history_count: usize,
    pub updater_status: String,
    pub updater_current_version: String,
    pub updater_available_version: String,
    pub updater_message: String,
    pub updater_notes: String,
    pub updater_progress: u32,
    pub active_hotkey: String,
    pub spotlight_conflict: bool,
    pub spotlight_disabled_by_spark: bool,
    pub hotkey_guidance: String,
    pub plugins: Vec<PluginDisplay>,
    pub plugin_count: usize,
    pub plugin_hotkeys: Vec<PluginHotkeyDisplay>,
    pub browser_sources: Vec<BrowserSourceDisplay>,
    pub github_token_saved: bool,
    pub github_token_draft: String,
    pub snippets: Vec<SnippetDisplay>,
    pub snippet_count: usize,
    pub snippet_id: String,
    pub snippet_name: String,
    pub snippet_keywords: String,
    pub snippet_body: String,
    pub snippet_sources: Vec<SnippetSourceDisplay>,
    pub quicklinks: Vec<QuicklinkDisplay>,
    pub quicklink_count: usize,
    pub quicklink_id: String,
    pub quicklink_name: String,
    pub quicklink_keyword: String,
    pub quicklink_url: String,
    pub marks: Vec<MarkDisplay>,
    pub mark_count: usize,
    pub webdav_server_url: String,
    pub webdav_username: String,
    pub webdav_password: String,
    pub webdav_password_saved: bool,
    pub webdav_remote_path: String,
    pub webdav_auto_sync: bool,
    pub webdav_allow_insecure_http: bool,
    pub webdav_last_status: String,
    pub webdav_last_sync: String,
    pub os_permissions: Vec<OsPermissionDisplay>,
    pub active_tab: String,
    pub help_topic: String,
    pub help_title_en: String,
    pub help_title_zh: String,
    pub help_trigger: String,
    pub help_found: bool,
    pub status_toast: String,
}

impl Default for State {
    fn default() -> Self {
        settings_state::default_state()
    }
}

#[draki_actions]
impl State {
    #[draki(on_mount)]
    pub fn load_settings(&mut self) {
        self.do_load_settings()
    }
    pub fn close_settings(&mut self) {
        self.do_close_settings()
    }
    pub fn select_tab(&mut self, tab: String) {
        self.do_select_tab(tab)
    }
    pub fn open_help(&mut self, topic: String) {
        self.do_open_help(topic)
    }
    pub fn close_help(&mut self) {
        self.do_close_help()
    }
    pub fn handle_escape(&mut self) {
        self.do_handle_escape()
    }
    pub fn set_theme_global(&mut self, pref: String) {
        self.do_set_theme_global(pref)
    }
    pub fn set_locale_pref(&mut self, pref: String) {
        self.do_set_locale_pref(pref)
    }
    pub fn toggle_launch_at_login(&mut self) {
        self.do_toggle_launch_at_login()
    }
    #[draki(on_plugin_event = "autostart:status")]
    pub fn on_autostart_status(&mut self, payload: String) {
        self.do_on_autostart_status(payload)
    }
    #[draki(on_plugin_event = "autostart:error")]
    pub fn on_autostart_error(&mut self, payload: String) {
        self.do_on_autostart_error(payload)
    }
    pub fn toggle_vim_mode(&mut self) {
        self.do_toggle_vim_mode()
    }
    pub fn toggle_query_history(&mut self) {
        self.do_toggle_query_history()
    }
    pub fn clear_query_history(&mut self) {
        self.do_clear_query_history()
    }
    #[draki(then = "apply_update_state")]
    pub fn check_for_updates(&mut self) -> crate::runtime_bridge::UpdateFuture {
        self.do_check_for_updates()
    }
    #[draki(then = "apply_update_state")]
    pub fn install_update(&mut self) -> crate::runtime_bridge::UpdateFuture {
        self.do_install_update()
    }
    pub fn apply_update_state(&mut self, state: crate::updater::SparkUpdateState) {
        self.do_apply_update_state(state)
    }
    #[draki(on_plugin_event = "spark-updater:state-changed")]
    pub fn on_updater_state(&mut self, payload: String) {
        self.do_on_updater_state(payload)
    }
    #[draki(on_plugin_event = "spark-host:locale-changed")]
    pub fn on_locale_changed(&mut self, payload: String) {
        self.do_on_locale_changed(payload)
    }
    #[draki(on_plugin_event = "spark-host:config-changed")]
    pub fn on_config_changed(&mut self) {
        self.do_on_config_changed()
    }
    pub fn delete_mark(&mut self, slot: String) {
        self.do_delete_mark(slot)
    }
    pub fn open_marks_file(&mut self) {
        self.do_open_marks_file()
    }
    pub fn toggle_plugin(&mut self, plugin_id: String) {
        self.do_toggle_plugin(plugin_id)
    }
    pub fn refresh_permissions(&mut self) {
        self.do_refresh_permissions()
    }
    pub fn request_os_permission(&mut self, id: String) {
        self.do_request_os_permission(id)
    }
    pub fn toggle_plugin_hotkey(&mut self, plugin_id: String) {
        self.do_toggle_plugin_hotkey(plugin_id)
    }
    pub fn open_keyboard_settings(&mut self) {
        self.do_open_keyboard_settings()
    }
    pub fn disable_spotlight_and_bind_cmd_space(&mut self) {
        self.do_disable_spotlight_and_bind_cmd_space()
    }
    pub fn restore_spotlight_hotkey(&mut self) {
        self.do_restore_spotlight_hotkey()
    }
    pub fn choose_custom_hotkey(&mut self, shortcut: String) {
        self.do_choose_custom_hotkey(shortcut)
    }
    pub fn toggle_browser_source(&mut self, source_id: String) {
        self.do_toggle_browser_source(source_id)
    }
    pub fn set_github_token_draft(&mut self, value: String) {
        self.do_set_github_token_draft(value)
    }
    pub fn save_github_token(&mut self, token: String) {
        self.do_save_github_token(token)
    }
    pub fn clear_github_token(&mut self) {
        self.do_clear_github_token()
    }
    #[draki(then = "note_reload")]
    pub fn reload_index(&mut self) -> crate::runtime_bridge::MessageFuture {
        self.do_reload_index()
    }
    pub fn note_reload(&mut self, message: String) {
        self.do_note_reload(message)
    }
    pub fn set_snippet_name(&mut self, value: String) {
        self.do_set_snippet_name(value)
    }
    pub fn set_snippet_keywords(&mut self, value: String) {
        self.do_set_snippet_keywords(value)
    }
    pub fn set_snippet_body(&mut self, value: String) {
        self.do_set_snippet_body(value)
    }
    pub fn edit_snippet(&mut self, id: String) {
        self.do_edit_snippet(id)
    }
    pub fn clear_snippet_draft(&mut self) {
        self.do_clear_snippet_draft()
    }
    pub fn append_snippet_token(&mut self, token: String) {
        self.do_append_snippet_token(token)
    }
    pub fn save_snippet(&mut self) {
        self.do_save_snippet()
    }
    pub fn delete_snippet(&mut self, id: String) {
        self.do_delete_snippet(id)
    }
    pub fn open_snippets_file(&mut self) {
        self.do_open_snippets_file()
    }
    pub fn import_snippet_source(&mut self, path: String) {
        self.do_import_snippet_source(path)
    }
    pub fn open_snippet_source(&mut self, path: String) {
        self.do_open_snippet_source(path)
    }
    pub fn set_quicklink_name(&mut self, value: String) {
        self.do_set_quicklink_name(value)
    }
    pub fn set_quicklink_keyword(&mut self, value: String) {
        self.do_set_quicklink_keyword(value)
    }
    pub fn set_quicklink_url(&mut self, value: String) {
        self.do_set_quicklink_url(value)
    }
    pub fn edit_quicklink(&mut self, id: String) {
        self.do_edit_quicklink(id)
    }
    pub fn clear_quicklink_draft(&mut self) {
        self.do_clear_quicklink_draft()
    }
    pub fn append_quicklink_token(&mut self, token: String) {
        self.do_append_quicklink_token(token)
    }
    pub fn save_quicklink(&mut self) {
        self.do_save_quicklink()
    }
    pub fn delete_quicklink(&mut self, id: String) {
        self.do_delete_quicklink(id)
    }
    pub fn open_quicklinks_file(&mut self) {
        self.do_open_quicklinks_file()
    }
    pub fn set_webdav_server_url(&mut self, value: String) {
        self.do_set_webdav_server_url(value)
    }
    pub fn set_webdav_username(&mut self, value: String) {
        self.do_set_webdav_username(value)
    }
    pub fn set_webdav_password(&mut self, value: String) {
        self.do_set_webdav_password(value)
    }
    pub fn set_webdav_remote_path(&mut self, value: String) {
        self.do_set_webdav_remote_path(value)
    }
    pub fn toggle_webdav_auto_sync(&mut self) {
        self.do_toggle_webdav_auto_sync()
    }
    pub fn toggle_webdav_allow_insecure_http(&mut self) {
        self.do_toggle_webdav_allow_insecure_http()
    }
    pub fn save_webdav(&mut self) {
        self.do_save_webdav()
    }
    pub fn clear_webdav(&mut self) {
        self.do_clear_webdav()
    }
    #[draki(then = "apply_webdav")]
    pub fn test_webdav(&mut self) -> crate::runtime_bridge::WebDavFuture {
        self.do_test_webdav()
    }
    #[draki(then = "apply_webdav")]
    pub fn push_webdav(&mut self) -> crate::runtime_bridge::WebDavFuture {
        self.do_push_webdav()
    }
    #[draki(then = "apply_webdav")]
    pub fn pull_webdav(&mut self) -> crate::runtime_bridge::WebDavFuture {
        self.do_pull_webdav()
    }
    pub fn apply_webdav(&mut self, feedback: crate::runtime_bridge::WebDavFeedback) {
        self.do_apply_webdav(feedback)
    }
}
