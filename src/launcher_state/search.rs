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
    pub(crate) fn do_init_runtime(&mut self) -> crate::runtime_bridge::BootstrapFuture {
        self.searching = true;
        crate::runtime_bridge::bootstrap_async()
    }
    pub(crate) fn do_apply_bootstrap(
        &mut self,
        snapshot: crate::runtime_bridge::BootstrapSnapshot,
    ) {
        self.active_hotkey = snapshot.active_hotkey;
        self.spotlight_conflict = snapshot.spotlight_conflict;
        self.spotlight_disabled_by_spark = snapshot.spotlight_disabled_by_spark;
        self.hotkey_guidance = snapshot.hotkey_guidance;
        self.show_onboarding = snapshot.show_onboarding;
        self.vim_mode = crate::runtime_bridge::load_vim_mode();
        self.effective_locale = crate::runtime_bridge::effective_locale();
        self.refresh_mark_chips();
        crate::runtime_bridge::apply_saved_theme();
        self.apply_search_snapshot(snapshot.search);
    }
    pub(crate) fn do_open_clipboard(&mut self) -> crate::runtime_bridge::SearchFuture {
        self.show_onboarding = false;
        self.clear_preview();
        self.set_query("cb ".to_string())
    }
    /// Search-field edits. A collapsed alias only receives the text after the pill.
    /// Backspace on an empty collapsed field restores the alias, including its trailing space.
    /// Explicitly opens the right-hand preview pane (folder contents or syntax-highlighted file)
    /// when pressing `→` / `⌘→` / `⌘P` on a file or directory.
    /// Opens a directory clicked inside the folder preview pane, or previews a clicked file.
    /// Opens an ancestor from the path bar. Directories (trailing `/`) are browsed.
    /// A final file segment is selected when it is on screen, otherwise previewed.
    /// Right-arrow drill handler (`→` / `⌘→`):
    /// Drills into an already-previewed directory (`~/Downloads/`) or a lazy sub-list
    /// (`Clipboard History →`, `Snippets →`, `AI Chat →`).
    /// Left-arrow handler (`←` / `⌘←`):
    /// - Steps up one directory when browsing `/` or `~`
    /// - Or closes the preview pane if opened on a global search
    /// - Or returns from a sub-list (`cb `) back to the empty quick actions.
    pub(crate) fn do_refresh_summon(&mut self) -> crate::runtime_bridge::SearchFuture {
        let explicit = crate::runtime_bridge::pending_summon_is_explicit();
        if !self.prepare_summon(explicit) {
            crate::runtime_bridge::discard_pending_summon();
            return crate::runtime_bridge::stale_search();
        }
        self.searching = true;
        crate::runtime_bridge::take_pending_summon_async()
    }
    pub(crate) fn prepare_summon(&mut self, explicit: bool) -> bool {
        self.cancel_mark_mode();
        self.refresh_mark_chips();
        self.vim_normal = false;
        self.show_cheatsheet = false;
        self.close_snippet_fill();
        if self.show_onboarding && !explicit {
            self.internal.summon_jump_armed = false;
            return false;
        }
        if explicit {
            self.show_onboarding = false;
        }
        self.internal.summon_jump_armed = true;
        true
    }
    pub(crate) fn do_set_query(&mut self, next: String) -> crate::runtime_bridge::SearchFuture {
        if self.vim_normal {
            return crate::runtime_bridge::stale_search();
        }
        self.internal.keyword_expanded = false;
        self.commit_query(next)
    }
    /// Search-field edits. A collapsed alias only receives the text after the pill.
    pub(crate) fn do_set_query_input(
        &mut self,
        visible: String,
    ) -> crate::runtime_bridge::SearchFuture {
        if self.vim_normal {
            return crate::runtime_bridge::stale_search();
        }
        let canonical = if !self.internal.keyword_expanded
            && collapsed_argument(
                &self.query,
                &self.trigger_kind,
                &self.internal.trigger_keyword,
            )
            .is_some()
        {
            join_keyword(&self.internal.trigger_keyword, &visible)
        } else {
            visible
        };
        self.internal.keyword_expanded = false;
        self.commit_query(canonical)
    }
    pub(crate) fn do_leave_trigger(
        &mut self,
        clear_all: bool,
    ) -> crate::runtime_bridge::SearchFuture {
        if clear_all {
            self.do_clear_trigger()
        } else {
            self.do_exit_trigger()
        }
    }
    /// Backspace on an empty collapsed field restores the alias, including its trailing space.
    pub(crate) fn do_exit_trigger(&mut self) -> crate::runtime_bridge::SearchFuture {
        if self.query_input.is_empty()
            && !self.internal.trigger_keyword.is_empty()
            && self.internal.trigger_keyword != "/"
            && self.internal.trigger_keyword != "~"
            && self.internal.trigger_keyword != "'"
            && self.trigger_kind != "none"
        {
            let restored = format!("{} ", self.internal.trigger_keyword);
            self.internal.keyword_expanded = true;
            self.clear_preview();
            return self.commit_query(restored);
        }
        crate::runtime_bridge::stale_search()
    }
    pub(crate) fn commit_query(&mut self, next: String) -> crate::runtime_bridge::SearchFuture {
        self.mark_mode.clear();
        self.internal.marks_restore = None;
        let next = self.prepare_committed_query(next);
        let resolved: crate::runtime_bridge::TriggerPresentation =
            crate::runtime_bridge::lookup_trigger_meta(&next);
        let keep_current = resolved.kind == "none"
            && collapsed_argument(&next, &self.trigger_kind, &self.internal.trigger_keyword)
                .is_some();
        let kind = if keep_current {
            self.trigger_kind.clone()
        } else {
            resolved.kind
        };
        let label = if keep_current {
            self.trigger_label.clone()
        } else {
            resolved.label
        };
        let keyword = if keep_current {
            self.internal.trigger_keyword.clone()
        } else {
            resolved.keyword
        };
        let placeholder = if keep_current {
            self.trigger_placeholder.clone()
        } else {
            resolved.placeholder
        };
        let icon_key = if keep_current {
            self.trigger_icon_key.clone()
        } else {
            resolved.icon_key
        };
        let tone = if keep_current {
            self.trigger_tone.clone()
        } else {
            resolved.tone
        };
        if kind != self.trigger_kind {
            self.remember_current();
        }
        self.apply_resolved_chrome(
            &next,
            TriggerChrome {
                kind: &kind,
                label: &label,
                keyword: &keyword,
                placeholder: &placeholder,
                icon_key: &icon_key,
                tone: &tone,
            },
        );
        if self.trigger_kind != "files" && self.trigger_kind != "live-grep" {
            self.preview_open = false;
        }
        self.sync_nav_flags();
        self.reconcile_surface();
        let engine = self.compose_engine_query();
        self.internal.clean_query = self.query.clone();
        self.internal.engine_query = engine.clone();
        self.searching = true;
        self.internal.preserve_toast_on_reload = false;
        self.status_toast.clear();
        crate::runtime_bridge::search_async(engine)
    }
    pub(crate) fn apply_resolved_chrome(&mut self, raw: &str, trigger: TriggerChrome<'_>) {
        let TriggerChrome {
            kind,
            label,
            keyword,
            placeholder,
            icon_key,
            tone,
        } = trigger;
        let chrome = query_chrome(
            raw,
            kind,
            label,
            keyword,
            placeholder,
            self.internal.keyword_expanded,
        );
        self.query = raw.to_string();
        self.query_input = chrome.input;
        self.trigger_kind = chrome.kind;
        self.trigger_label = chrome.label;
        self.internal.trigger_keyword = chrome.keyword;
        self.trigger_placeholder = chrome.placeholder;
        if self.trigger_kind == "none" {
            self.trigger_icon_key.clear();
            self.trigger_tone.clear();
        } else {
            self.trigger_icon_key = icon_key.to_string();
            self.trigger_tone = tone.to_string();
        }
    }
    pub(crate) fn do_apply_search_results(
        &mut self,
        snapshot: crate::runtime_bridge::SearchSnapshot,
    ) -> crate::runtime_bridge::PreviewFuture {
        self.apply_search_snapshot(snapshot);
        self.maybe_load_selected_preview(false)
    }
    pub(crate) fn do_clear_trigger(&mut self) -> crate::runtime_bridge::SearchFuture {
        if self.trigger_kind == "none" {
            return crate::runtime_bridge::stale_search();
        }
        self.clear_preview();
        if (self.trigger_kind == "files"
            && (self.internal.trigger_keyword.is_empty()
                || self.internal.trigger_keyword == "/"
                || self.internal.trigger_keyword == "~"))
            || (self.trigger_kind == "marks" && self.internal.trigger_keyword == "'")
        {
            self.internal.keyword_expanded = false;
            return self.commit_query(String::new());
        }
        self.internal.keyword_expanded = false;
        self.commit_query(strip_keyword(&self.query, &self.internal.trigger_keyword))
    }
    pub(crate) fn do_reload_host_config(&mut self) -> crate::runtime_bridge::SearchFuture {
        self.vim_mode = crate::runtime_bridge::load_vim_mode();
        if !self.vim_mode {
            self.vim_normal = false;
            self.show_cheatsheet = false;
        }
        self.effective_locale = crate::runtime_bridge::effective_locale();
        self.refresh_mark_chips();
        if !self.mark_mode.is_empty() {
            return crate::runtime_bridge::stale_search();
        }
        if crate::runtime_bridge::launcher_is_visible() {
            self.internal.preserve_toast_on_reload = !self.status_toast.is_empty();
            self.searching = true;
            crate::runtime_bridge::search_async(self.compose_engine_query())
        } else {
            crate::runtime_bridge::stale_search()
        }
    }
    pub(crate) fn do_apply_locale(&mut self, payload: String) {
        let trimmed = payload.trim();
        if trimmed == "en" || trimmed == "zh-CN" {
            self.effective_locale = trimmed.to_string();
        } else {
            self.effective_locale = crate::runtime_bridge::effective_locale();
        }
    }
    pub(crate) fn apply_search_snapshot(
        &mut self,
        snapshot: crate::runtime_bridge::SearchSnapshot,
    ) {
        let superseded = snapshot.stale
            || (snapshot.generation != 0
                && !crate::runtime_bridge::is_latest_search_generation(snapshot.generation));
        if superseded {
            self.internal.summon_jump_armed = false;
            if self.internal.jump_nav {
                self.internal.jump_nav = false;
                self.internal.pending_jump_id.clear();
            }
            if self.query.is_empty() {
                self.searching = false;
            }
            return;
        }
        let display_query = if snapshot.query == self.internal.engine_query
            && !self.internal.clean_query.is_empty()
        {
            self.internal.clean_query.clone()
        } else {
            self.internal.clean_query = snapshot.query.clone();
            self.internal.engine_query = snapshot.query.clone();
            snapshot.query.clone()
        };
        let previous_jump = self.current_jump_entry();
        let previous_query = self.query.clone();
        let previous_ids: Vec<String> = self.items.iter().map(|item| item.id.clone()).collect();
        let previous_id = previous_ids.get(self.selected_index).cloned();
        self.apply_resolved_chrome(
            &display_query,
            TriggerChrome {
                kind: &snapshot.trigger_kind,
                label: &snapshot.trigger_label,
                keyword: &snapshot.trigger_keyword,
                placeholder: &snapshot.trigger_placeholder,
                icon_key: &snapshot.trigger_icon_key,
                tone: &snapshot.trigger_tone,
            },
        );
        self.items = map_items(snapshot.items);
        self.searching = false;
        let preserved_index =
            previous_id.and_then(|id| self.items.iter().position(|item| item.id == id));
        let pending_select = if self.internal.pending_select_path.is_empty() {
            None
        } else {
            Some(std::mem::take(&mut self.internal.pending_select_path))
        };
        let target_select = pending_select.or(snapshot.select_path);
        let pinned_index = Self::matched_select_index(&target_select, &self.items);
        if let Some(index) = pinned_index {
            self.selected_index = index;
        } else {
            self.selected_index = preserved_index.unwrap_or(0);
        }
        if !self.internal.pending_jump_id.is_empty() {
            let id = std::mem::take(&mut self.internal.pending_jump_id);
            if let Some(index) = self.items.iter().position(|item| item.id == id) {
                self.selected_index = index;
            }
        }
        let preserve_toast = std::mem::take(&mut self.internal.preserve_toast_on_reload);
        if !preserve_toast {
            self.status_toast = snapshot.status_hint;
        }
        self.buffer_count = snapshot.buffer_count;
        self.sync_selection();
        let list_changed = previous_ids.len() != self.items.len()
            || previous_ids
                .iter()
                .zip(self.items.iter())
                .any(|(previous, item)| previous != &item.id);
        if (list_changed || pinned_index.is_some())
            && !self.items.is_empty()
            && let Some(handle) = crate::runtime_bridge::current_app_handle()
        {
            let _ = handle.scroll_to_item(
                draki_runtime::PRIMARY_WINDOW_LABEL,
                "spark-results",
                self.selected_index,
            );
        }
        if matches!(self.trigger_kind.as_str(), "files" | "live-grep")
            && !self.selected_path.is_empty()
        {
            self.preview_open = true;
        } else if self.selected_path.is_empty() {
            self.clear_preview();
        }
        self.sync_nav_flags();
        if self.internal.summon_jump_armed {
            self.internal.summon_jump_armed = false;
            if !self.internal.jump_nav
                && (self.query != previous_query || self.current_jump_entry() != previous_jump)
            {
                self.push_past_location(previous_jump);
            }
        }
        self.internal.jump_nav = false;
        self.capture_visible_origin();
        self.reconcile_surface();
    }
}
