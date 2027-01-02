#[allow(unused_imports)]
use super::super::{
    ControlChoiceDisplay, DisplayItem, PathBreadcrumbDisplay, PreviewDirEntryDisplay,
    SecondaryActionDisplay, State,
};
#[allow(unused_imports)]
use super::rows::*;
#[allow(unused_imports)]
use super::triggers::*;
#[allow(unused_imports)]
use super::types::*;

impl State {
    pub(crate) fn do_activate_selected(
        &mut self,
        skip_controls: bool,
    ) -> crate::runtime_bridge::ActionFuture {
        if skip_controls
            && self
                .items
                .get(self.selected_index)
                .is_some_and(|item| !item.control_kind.is_empty())
        {
            return crate::runtime_bridge::idle_action("");
        }
        let Some(item) = self.items.get(self.selected_index).cloned() else {
            return crate::runtime_bridge::idle_action("Nothing selected");
        };
        if !self.mark_mode.is_empty() {
            self.mark_mode.clear();
            self.internal.marks_restore = None;
        }
        if item.icon_key == "qrcode" && !item.path.is_empty() {
            self.preview_open = true;
            self.preview_loading = false;
            self.preview_path = item.path.clone();
            self.preview_name = item.title.clone();
            self.preview_kind = "image".to_string();
            self.preview_image_path = item.path.clone();
            self.preview_summary = item.subtitle.clone();
            self.preview_markdown.clear();
            self.sync_nav_flags();
        }
        let id = item.id;
        self.record_current_query_history();
        self.status_toast = "Working…".to_string();
        crate::runtime_bridge::activate_async(id)
    }
    pub(crate) fn do_apply_action_feedback(
        &mut self,
        feedback: crate::runtime_bridge::ActionFeedback,
    ) {
        if !feedback.snippet_fill_id.is_empty() {
            self.open_snippet_fill(&feedback);
        }
        if feedback.refresh {
            self.apply_search_snapshot(feedback.search);
        }
        self.refresh_mark_chips();
        if !feedback.toast.is_empty() {
            self.status_toast = feedback.toast;
        }
        self.searching = false;
    }
    /// Right-arrow drill handler (`→` / `⌘→`):
    /// Drills into an already-previewed directory (`~/Downloads/`) or a lazy sub-list
    /// (`Clipboard History →`, `Snippets →`, `AI Chat →`).
    pub(crate) fn do_drill_into_selected(&mut self) -> crate::runtime_bridge::SearchFuture {
        let Some(item) = self.items.get(self.selected_index).cloned() else {
            return crate::runtime_bridge::stale_search();
        };
        if !item.path.is_empty()
            && matches!(item.kind.as_str(), "folder" | "directory")
            && !item.autocomplete.is_empty()
        {
            self.remember_current();
            self.preview_open = true;
            self.internal.keyword_expanded = false;
            return self.commit_query(item.autocomplete);
        }
        if !item.path.is_empty() {
            return crate::runtime_bridge::stale_search();
        }
        if item.autocomplete.is_empty() || item.autocomplete == self.query {
            return crate::runtime_bridge::stale_search();
        }
        self.remember_current();
        self.internal.keyword_expanded = false;
        self.commit_query(item.autocomplete)
    }
    /// Left-arrow handler (`←` / `⌘←`):
    /// - Steps up one directory when browsing `/` or `~`
    /// - Or closes the preview pane if opened on a global search
    /// - Or returns from a sub-list (`cb `) back to the empty quick actions.
    pub(crate) fn do_step_back(&mut self) -> crate::runtime_bridge::SearchFuture {
        if self.trigger_kind == "files"
            && let Some(parent) = parent_browse_query(&self.query)
        {
            self.remember_current();
            self.internal.keyword_expanded = false;
            return self.commit_query(parent);
        }
        if self.preview_open && self.trigger_kind != "files" {
            self.clear_preview();
            return crate::runtime_bridge::stale_search();
        }
        if self.trigger_kind == "none" {
            return crate::runtime_bridge::stale_search();
        }
        self.remember_current();
        self.clear_preview();
        self.internal.keyword_expanded = false;
        self.commit_query(String::new())
    }
    pub(crate) fn do_reveal_selected_in_finder(&mut self) {
        let target = if !self.preview_path.is_empty() && self.preview_open {
            self.preview_path.clone()
        } else {
            self.selected_path.clone()
        };
        if target.is_empty() {
            self.status_toast = "Nothing to reveal".to_string();
            return;
        }
        match crate::runtime_bridge::reveal_path(&target) {
            Ok(()) => {
                self.record_current_query_history();
                self.status_toast = revealed_toast_for_os(std::env::consts::OS).to_string();
            }
            Err(err) => self.status_toast = format!("Reveal failed: {err}"),
        }
    }
    pub(crate) fn do_toggle_buffer_selected(&mut self) {
        let Some(item) = self.items.get(self.selected_index) else {
            return;
        };
        let kind = item.kind.as_str();
        if !matches!(kind, "file" | "folder" | "directory") || item.path.is_empty() {
            return;
        }
        let path = item.path.clone();
        let (toast, count) = crate::runtime_bridge::toggle_buffered_path(&path);
        self.record_current_query_history();
        self.buffer_count = count;
        self.status_toast = toast;
    }
    pub(crate) fn do_copy_selected_path(&mut self) {
        let text = if !self.preview_path.is_empty() && self.preview_open {
            self.preview_path.clone()
        } else if !self.selected_path.is_empty() {
            self.selected_path.clone()
        } else if let Some(item) = self.items.get(self.selected_index) {
            if !item.preview_text.is_empty() {
                item.preview_text.clone()
            } else if !item.subtitle.is_empty() {
                item.subtitle.clone()
            } else {
                item.title.clone()
            }
        } else {
            String::new()
        };
        if text.is_empty() {
            self.status_toast = "Nothing to copy".to_string();
            return;
        }
        match crate::runtime_bridge::copy_text(&text) {
            Ok(()) => {
                self.record_current_query_history();
                if self.selected_path.is_empty() && self.preview_path.is_empty() {
                    self.status_toast = format!("Copied: {text}");
                } else {
                    self.status_toast = format!("Copied path: {text}");
                }
            }
            Err(err) => self.status_toast = format!("Copy failed: {err}"),
        }
    }
    pub(crate) fn do_run_command(&mut self, cmd: String) {
        if let Some(action) = cmd.strip_prefix("onboarding:") {
            self.do_onboarding_action(action.to_string());
            return;
        }
        if let Some(raw_delta) = cmd.strip_prefix("scroll:") {
            if let Ok(delta) = raw_delta.parse::<i32>() {
                self.do_scroll_preview(delta);
            }
            return;
        }
        match cmd.as_str() {
            "quick-look" => self.do_quick_look_selected(),
            "close-preview" => self.clear_preview(),
            "reveal" => self.do_reveal_selected_in_finder(),
            "buffer" => self.do_toggle_buffer_selected(),
            "copy-path" => self.do_copy_selected_path(),
            "insert" => self.do_enter_insert(),
            "cheatsheet" => self.do_toggle_cheatsheet(),
            "yank" => self.do_yank_selected(),
            "settings" => self.do_open_settings(),
            "submit-snippet" => self.do_submit_snippet_fill(),
            _ => {}
        }
    }
    #[cfg(test)]
    pub(crate) fn open_settings(&mut self) {
        self.do_open_settings();
    }
    #[cfg(test)]
    pub(crate) fn enter_insert(&mut self) {
        self.do_enter_insert();
    }
    #[cfg(test)]
    pub(crate) fn toggle_buffer_selected(&mut self) {
        self.do_toggle_buffer_selected();
    }
    #[cfg(test)]
    pub(crate) fn submit_snippet_fill(&mut self) {
        self.do_submit_snippet_fill();
    }
    pub(crate) fn do_handle_escape(&mut self) -> crate::runtime_bridge::SearchFuture {
        if self.show_history_overlay {
            self.cancel_history_overlay();
            return crate::runtime_bridge::stale_search();
        }
        if self.show_action_drawer {
            if self.vim_mode && !self.action_drawer_normal {
                self.action_drawer_normal = true;
            } else {
                self.do_close_action_drawer();
            }
            return crate::runtime_bridge::stale_search();
        }
        if self.show_snippet_fill {
            self.close_snippet_fill();
            return crate::runtime_bridge::stale_search();
        }
        if self.show_cheatsheet {
            self.show_cheatsheet = false;
            return crate::runtime_bridge::stale_search();
        }
        if self.show_onboarding {
            self.show_onboarding = false;
            return crate::runtime_bridge::stale_search();
        }
        if self.cancel_mark_mode() {
            return crate::runtime_bridge::stale_search();
        }
        if self.vim_mode && !self.vim_normal {
            self.vim_normal = true;
            self.capture_visible_origin();
            self.refresh_ghost_suggestion();
            return crate::runtime_bridge::stale_search();
        }
        if !self.vim_mode {
            if self.preview_open {
                self.clear_preview();
                return crate::runtime_bridge::stale_search();
            }
            if !self.query.is_empty() || !self.query_input.is_empty() || self.trigger_kind != "none"
            {
                self.clear_preview();
                self.internal.ring_dir.clear();
                self.internal.keyword_expanded = false;
                return self.commit_query(String::new());
            }
        }
        self.vim_normal = false;
        self.show_cheatsheet = false;
        crate::runtime_bridge::hide_launcher();
        crate::runtime_bridge::stale_search()
    }
    pub(crate) fn do_yank_selected(&mut self) {
        let Some(yanked) = self.selected_yank() else {
            self.status_toast = "Nothing to copy".to_string();
            return;
        };
        match crate::runtime_bridge::copy_text(&yanked.text) {
            Ok(()) => {
                self.record_current_query_history();
                self.status_toast = yanked.toast;
            }
            Err(err) => self.status_toast = format!("Copy failed: {err}"),
        }
    }
    pub(crate) fn do_open_settings(&mut self) {
        self.show_onboarding = false;
        crate::runtime_bridge::open_settings();
    }
    pub(crate) fn do_onboarding_action(&mut self, action: String) {
        if let Some(shortcut) = action.strip_prefix("hotkey:") {
            match crate::runtime_bridge::choose_custom_hotkey(shortcut) {
                Ok(view) => {
                    self.apply_hotkey_view(
                        view,
                        format!("Hotkey saved as {shortcut}. Restart Spark to bind it."),
                    );
                    self.show_onboarding = false;
                }
                Err(err) => self.status_toast = format!("Hotkey not applied: {err}"),
            }
            return;
        }
        match action.as_str() {
            "keyboard" => match crate::runtime_bridge::open_keyboard_settings() {
                Ok(view) => self.apply_hotkey_view(view, "Opened Keyboard settings".to_string()),
                Err(err) => self.status_toast = format!("Could not open Keyboard settings: {err}"),
            },
            "spotlight" => match crate::runtime_bridge::disable_spotlight_and_bind_cmd_space() {
                Ok(view) => {
                    self.apply_hotkey_view(
                        view,
                        "Cmd+Space saved. Restart Spark to bind it.".to_string(),
                    );
                    self.show_onboarding = false;
                }
                Err(err) => self.status_toast = format!("Could not disable Spotlight: {err}"),
            },
            _ => match crate::runtime_bridge::dismiss_onboarding() {
                Ok(view) => {
                    self.apply_hotkey_view(view, String::new());
                    self.show_onboarding = false;
                }
                Err(err) => {
                    self.show_onboarding = false;
                    self.status_toast = format!("Could not save onboarding choice: {err}");
                }
            },
        }
    }
    pub(crate) fn selected_yank(&self) -> Option<crate::runtime_bridge::YankedValue> {
        let item = self.items.get(self.selected_index)?;
        crate::runtime_bridge::yank_selected_value(&crate::runtime_bridge::YankSource {
            kind: &item.kind,
            title: &item.title,
            subtitle: &item.subtitle,
            path: &item.path,
            preview_text: &item.preview_text,
            badge: &item.badge,
            icon_key: &item.icon_key,
        })
    }
    pub(crate) fn apply_hotkey_view(
        &mut self,
        view: crate::runtime_bridge::HotkeyView,
        toast: String,
    ) {
        self.active_hotkey = view.active_hotkey;
        self.spotlight_conflict = view.spotlight_conflict;
        self.spotlight_disabled_by_spark = view.spotlight_disabled_by_spark;
        self.hotkey_guidance = view.hotkey_guidance;
        if !view.show_onboarding {
            self.show_onboarding = false;
        }
        if !toast.is_empty() {
            self.status_toast = toast;
        }
    }
}
