use super::super::*;
use super::plugins::{map_browser_sources, map_hotkeys, map_plugins};
use super::quicklinks::map_quicklinks;
impl State {
    pub(crate) fn do_load_settings(&mut self) {
        self.reload_local();
        self.active_tab = crate::runtime_bridge::current_settings_tab();
        if crate::runtime_bridge::take_return_to_help_index() {
            self.do_open_help("index".to_string());
        }
        crate::runtime_bridge::apply_saved_theme();
    }
    pub(crate) fn do_close_settings(&mut self) {
        crate::runtime_bridge::close_settings();
    }
    pub(crate) fn do_set_theme_global(&mut self, pref: String) {
        self.theme_pref = crate::runtime_bridge::set_theme_global(&pref);
    }
    pub(crate) fn do_set_locale_pref(&mut self, pref: String) {
        match crate::runtime_bridge::save_locale_pref(&pref) {
            Ok((saved, effective)) => {
                self.locale_pref = saved;
                self.effective_locale = effective;
            }
            Err(err) => self.status_toast = format!("Could not save language: {err}"),
        }
    }
    pub(crate) fn do_toggle_launch_at_login(&mut self) {
        let desired = !self.launch_at_login;
        let outcome = crate::runtime_bridge::set_autostart_enabled(desired);
        self.apply_autostart_toggle(outcome);
    }
    pub(crate) fn apply_autostart_view(&mut self, view: crate::runtime_bridge::AutostartView) {
        self.launch_at_login = view.enabled;
        self.autostart_error = if view.error.is_empty() {
            String::new()
        } else {
            self.format_autostart_ui_error(&view.error)
        };
    }
    pub(crate) fn apply_autostart_toggle(
        &mut self,
        outcome: Result<bool, crate::runtime_bridge::AutostartToggleError>,
    ) {
        match outcome {
            Ok(enabled) => {
                self.launch_at_login = enabled;
                self.autostart_error.clear();
            }
            Err(err) => {
                self.launch_at_login = err.actual_enabled;
                let formatted = self.format_autostart_ui_error(&err.message);
                self.autostart_error = formatted.clone();
                self.status_toast = formatted;
            }
        }
    }
    pub(crate) fn do_on_autostart_status(&mut self, payload: String) {
        if let Ok(status) =
            serde_json::from_str::<draki_plugin_autostart::AutostartStatus>(&payload)
            && (status.app_name.is_empty()
                || status.app_name == crate::autostart::SPARK_AUTOSTART_APP_ID)
        {
            self.launch_at_login = status.enabled;
            self.autostart_error.clear();
        }
    }
    pub(crate) fn do_on_autostart_error(&mut self, payload: String) {
        let cleaned = crate::autostart::sanitize_autostart_error_text(&payload, None);
        let formatted = self.format_autostart_ui_error(&cleaned);
        self.launch_at_login = crate::runtime_bridge::load_autostart_view().enabled;
        self.autostart_error = formatted.clone();
        self.status_toast = formatted;
    }
    fn format_autostart_ui_error(&self, detail: &str) -> String {
        let prefix = if self.effective_locale.eq_ignore_ascii_case("zh-CN") {
            "无法更新开机自启"
        } else {
            "Could not update Launch at Login"
        };
        format!("{prefix}: {detail}")
    }
    pub(crate) fn do_toggle_vim_mode(&mut self) {
        self.vim_mode = !self.vim_mode;
        if let Err(err) = crate::runtime_bridge::save_vim_mode(self.vim_mode) {
            self.vim_mode = !self.vim_mode;
            self.status_toast = format!("Could not save Vim mode: {err}");
        }
    }
    pub(crate) fn do_check_for_updates(&mut self) -> crate::runtime_bridge::UpdateFuture {
        self.updater_status = "checking".to_string();
        self.updater_message = "Checking for updates…".to_string();
        crate::runtime_bridge::check_updates_async()
    }
    pub(crate) fn do_install_update(&mut self) -> crate::runtime_bridge::UpdateFuture {
        self.updater_status = "downloading".to_string();
        self.updater_message = "Downloading update".to_string();
        crate::runtime_bridge::install_update_async()
    }
    pub(crate) fn do_apply_update_state(&mut self, state: crate::updater::SparkUpdateState) {
        self.updater_status = state.status;
        self.updater_current_version = state.current_version;
        self.updater_available_version = state.available_version;
        self.updater_message = state.message;
        self.updater_notes = state.release_notes;
        self.updater_progress = u32::from(state.progress_percent);
    }
    pub(crate) fn do_on_updater_state(&mut self, payload: String) {
        if let Ok(state) = serde_json::from_str::<crate::updater::SparkUpdateState>(&payload) {
            self.apply_update_state(state);
        }
    }
    pub(crate) fn do_on_locale_changed(&mut self, payload: String) {
        let trimmed = payload.trim();
        if trimmed == "en" || trimmed == "zh-CN" {
            self.effective_locale = trimmed.to_string();
        } else {
            self.effective_locale = crate::runtime_bridge::effective_locale();
        }
        self.locale_pref = crate::runtime_bridge::load_locale_pref();
    }
    pub(crate) fn do_open_keyboard_settings(&mut self) {
        match crate::runtime_bridge::open_keyboard_settings() {
            Ok(view) => self.apply_hotkey_view(view, "Opened Keyboard settings"),
            Err(err) => self.status_toast = format!("Could not open Keyboard settings: {err}"),
        }
    }
    pub(crate) fn do_disable_spotlight_and_bind_cmd_space(&mut self) {
        match crate::runtime_bridge::disable_spotlight_and_bind_cmd_space() {
            Ok(view) => self.apply_hotkey_view(view, "Cmd+Space saved. Restart Spark to bind it."),
            Err(err) => self.status_toast = format!("Could not disable Spotlight: {err}"),
        }
    }
    pub(crate) fn do_restore_spotlight_hotkey(&mut self) {
        match crate::runtime_bridge::restore_spotlight_hotkey() {
            Ok(view) => self.apply_hotkey_view(view, "Spotlight hotkey restored"),
            Err(err) => self.status_toast = format!("Could not restore Spotlight: {err}"),
        }
    }
    pub(crate) fn do_choose_custom_hotkey(&mut self, shortcut: String) {
        match crate::runtime_bridge::choose_custom_hotkey(&shortcut) {
            Ok(view) => self.apply_hotkey_view(
                view,
                &format!("Hotkey saved as {shortcut}. Restart Spark to bind it."),
            ),
            Err(err) => self.status_toast = format!("Hotkey not applied: {err}"),
        }
    }
    pub(crate) fn do_reload_index(&mut self) -> crate::runtime_bridge::MessageFuture {
        self.status_toast = "Reloading apps…".to_string();
        crate::runtime_bridge::reload_index_async()
    }
    pub(crate) fn do_note_reload(&mut self, message: String) {
        self.status_toast = message;
    }
    pub(crate) fn reload_local(&mut self) {
        self.theme_pref = crate::runtime_bridge::load_theme_pref();
        self.locale_pref = crate::runtime_bridge::load_locale_pref();
        self.effective_locale = crate::runtime_bridge::effective_locale();
        self.apply_autostart_view(crate::runtime_bridge::load_autostart_view());
        self.vim_mode = crate::runtime_bridge::load_vim_mode();
        self.apply_update_state(crate::runtime_bridge::updater_snapshot());
        let hotkey = crate::runtime_bridge::current_hotkey_view();
        self.apply_hotkey_view(hotkey, "");
        self.plugins = map_plugins(crate::runtime_bridge::list_plugins());
        self.plugin_count = self.plugins.len();
        self.plugin_hotkeys = map_hotkeys(crate::runtime_bridge::list_plugin_hotkeys());
        self.browser_sources = map_browser_sources(crate::runtime_bridge::list_browser_sources());
        self.github_token_saved = crate::runtime_bridge::github_token_saved();
        self.replace_snippets(crate::runtime_bridge::list_snippets());
        self.snippet_sources = crate::runtime_bridge::discover_vscode_snippet_sources()
            .into_iter()
            .map(|source| SnippetSourceDisplay {
                id: source.id,
                label: source.label,
                path: source.path,
                file_count: source.file_count,
            })
            .collect();
        self.quicklinks = map_quicklinks(crate::runtime_bridge::list_quicklinks());
        self.quicklink_count = self.quicklinks.len();
        self.reload_marks();
        self.apply_webdav_view(crate::runtime_bridge::load_webdav_config());
        self.do_refresh_permissions();
    }
    pub(crate) fn apply_hotkey_view(
        &mut self,
        view: crate::runtime_bridge::HotkeyView,
        toast: &str,
    ) {
        self.active_hotkey = view.active_hotkey;
        self.spotlight_conflict = view.spotlight_conflict;
        self.spotlight_disabled_by_spark = view.spotlight_disabled_by_spark;
        self.hotkey_guidance = view.hotkey_guidance;
        if !(!toast.is_empty()) {
            return;
        }
        self.status_toast = toast.to_string();
    }
}
