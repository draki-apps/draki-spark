//! Launcher state wiring for Zsh-style query history, `Ctrl+R` search, and ghost autosuggestions.

use super::super::State;
use super::history_format::{current_unix_ms, map_history_hit};
use super::types::{HistoryOverlayRestore, TriggerChrome};

/// Suppresses inline ghost preview on very long inputs so it never overflows horizontally.
const MAX_GHOST_INPUT_CHARS: usize = 48;

impl State {
    /// Records the active launcher query upon result execution/activation.
    pub(crate) fn record_current_query_history(&self) {
        let trimmed = self.query.trim();
        if trimmed.is_empty() {
            return;
        }
        let trigger = (self.trigger_kind != "none").then_some(self.trigger_kind.as_str());
        let _ = crate::runtime_bridge::record_query_history(trimmed, trigger);
    }

    /// Recomputes `< 0.1ms` inline ghost completion suffix for the current search bar input.
    pub(crate) fn refresh_ghost_suggestion(&mut self) {
        if self.show_history_overlay
            || self.show_action_drawer
            || self.show_snippet_fill
            || self.show_onboarding
            || (self.vim_mode && self.vim_normal)
            || !self.mark_mode.is_empty()
            || self.query_input.trim().is_empty()
            || self.query_input.chars().count() > MAX_GHOST_INPUT_CHARS
            || crate::runtime_bridge::is_sensitive_history_mode(&self.query, &self.trigger_kind)
        {
            self.ghost_suffix.clear();
            self.internal.ghost_full_query.clear();
            return;
        }

        if let Some(matched) = crate::runtime_bridge::suggest_query_history(&self.query)
            && !matched.ghost_suffix.is_empty()
            && !matched.ghost_suffix.contains(['\n', '\r'])
        {
            self.ghost_suffix = matched.ghost_suffix;
            self.internal.ghost_full_query = matched.full_query;
        } else {
            self.ghost_suffix.clear();
            self.internal.ghost_full_query.clear();
        }
    }

    pub(crate) fn do_set_history_query(&mut self, next: String) {
        if !self.show_history_overlay {
            return;
        }
        self.history_query = next;
        self.history_selected_index = 0;
        self.rebuild_history_overlay();
    }

    pub(crate) fn do_history_action(
        &mut self,
        cmd: String,
    ) -> crate::runtime_bridge::SearchFuture {
        match cmd.as_str() {
            "open" => {
                if self.show_history_overlay {
                    self.step_history_overlay_wrap(1);
                } else {
                    self.open_history_overlay();
                }
                crate::runtime_bridge::stale_search()
            }
            "close" => {
                self.cancel_history_overlay();
                crate::runtime_bridge::stale_search()
            }
            "overlay-next" => {
                self.move_history_overlay(1);
                crate::runtime_bridge::stale_search()
            }
            "overlay-prev" => {
                self.move_history_overlay(-1);
                crate::runtime_bridge::stale_search()
            }
            "overlay-enter" => {
                self.select_history_overlay_entry(self.history_selected_index, true)
            }
            "overlay-tab" => {
                self.select_history_overlay_entry(self.history_selected_index, false)
            }
            "overlay-delete" => {
                self.delete_selected_history_entry();
                crate::runtime_bridge::stale_search()
            }
            "prev" => self.step_history_input(true),
            "next" => self.step_history_input(false),
            "accept-full" => self.accept_ghost_suggestion(true),
            "accept-word" => self.accept_ghost_suggestion(false),
            "open-clipboard" => self.do_open_clipboard(),
            _ => self.dispatch_parameterized_history_action(&cmd),
        }
    }

    fn dispatch_parameterized_history_action(
        &mut self,
        cmd: &str,
    ) -> crate::runtime_bridge::SearchFuture {
        if let Some(raw_idx) = cmd.strip_prefix("select:") {
            if let Ok(idx) = raw_idx.parse::<usize>()
                && idx < self.history_entries.len()
            {
                self.history_selected_index = idx;
            }
            return crate::runtime_bridge::stale_search();
        }
        if let Some(raw_idx) = cmd.strip_prefix("exec:")
            && let Ok(idx) = raw_idx.parse::<usize>()
        {
            return self.select_history_overlay_entry(idx, true);
        }
        if let Some(raw_idx) = cmd.strip_prefix("fill:")
            && let Ok(idx) = raw_idx.parse::<usize>()
        {
            return self.select_history_overlay_entry(idx, false);
        }
        if let Some(raw_id) = cmd
            .strip_prefix("delete:")
            .or_else(|| cmd.strip_suffix(":delete"))
            && let Ok(id) = raw_id.parse::<i64>()
        {
            self.delete_history_entry_by_id(id);
        }
        crate::runtime_bridge::stale_search()
    }

    pub(crate) fn open_history_overlay(&mut self) {
        self.do_close_action_drawer();
        self.show_cheatsheet = false;
        self.cancel_mark_mode();
        self.internal.history_restore = Some(HistoryOverlayRestore {
            query: self.query.clone(),
            keyword_expanded: self.internal.keyword_expanded,
            items: self.items.clone(),
            selected_index: self.selected_index,
            preview_open: self.preview_open,
            status_toast: self.status_toast.clone(),
            vim_normal: self.vim_normal,
        });
        self.show_history_overlay = true;
        self.history_query.clear();
        self.history_selected_index = 0;
        self.ghost_suffix.clear();
        self.internal.ghost_full_query.clear();
        self.rebuild_history_overlay();
    }

    pub(crate) fn close_history_overlay_discard(&mut self) {
        self.show_history_overlay = false;
        self.history_query.clear();
        self.history_selected_index = 0;
        self.history_entries.clear();
        self.internal.history_restore = None;
    }

    pub(crate) fn cancel_history_overlay(&mut self) {
        self.show_history_overlay = false;
        self.history_query.clear();
        self.history_selected_index = 0;
        self.history_entries.clear();
        if let Some(saved) = self.internal.history_restore.take() {
            self.vim_normal = saved.vim_normal;
            self.internal.keyword_expanded = saved.keyword_expanded;
            let meta = crate::runtime_bridge::lookup_trigger_meta(&saved.query);
            let chrome = TriggerChrome {
                kind: &meta.kind,
                label: &meta.label,
                keyword: &meta.keyword,
                placeholder: &meta.placeholder,
                icon_key: &meta.icon_key,
                tone: &meta.tone,
            };
            self.apply_resolved_chrome(&saved.query, chrome);
            self.items = saved.items;
            self.selected_index = if self.items.is_empty() {
                0
            } else {
                saved.selected_index.min(self.items.len() - 1)
            };
            self.preview_open = saved.preview_open;
            self.status_toast = saved.status_toast;
            self.sync_selection();
            self.sync_nav_flags();
            self.reconcile_surface();
        }
        self.refresh_ghost_suggestion();
    }

    fn move_history_overlay(&mut self, delta: i32) {
        if !self.show_history_overlay || self.history_entries.is_empty() {
            return;
        }
        let len = self.history_entries.len() as i32;
        let next = (self.history_selected_index as i32 + delta).clamp(0, len - 1);
        self.history_selected_index = next as usize;
    }

    fn step_history_overlay_wrap(&mut self, delta: i32) {
        if !self.show_history_overlay || self.history_entries.is_empty() {
            return;
        }
        let len = self.history_entries.len();
        if delta > 0 {
            self.history_selected_index = (self.history_selected_index + 1) % len;
        } else if delta < 0 {
            self.history_selected_index = (self.history_selected_index + len - 1) % len;
        }
    }

    fn select_history_overlay_entry(
        &mut self,
        index: usize,
        execute: bool,
    ) -> crate::runtime_bridge::SearchFuture {
        let Some(selected) = self.history_entries.get(index).cloned() else {
            self.cancel_history_overlay();
            return crate::runtime_bridge::stale_search();
        };
        self.close_history_overlay_discard();
        self.do_enter_insert();
        self.internal.keyword_expanded = false;
        if execute {
            let meta = crate::runtime_bridge::lookup_trigger_meta(&selected.query);
            let tk = (meta.kind != "none").then_some(meta.kind.as_str());
            let _ = crate::runtime_bridge::record_query_history(&selected.query, tk);
        }
        self.commit_query(selected.query)
    }

    fn delete_selected_history_entry(&mut self) {
        if !self.show_history_overlay {
            return;
        }
        let Some(id) = self
            .history_entries
            .get(self.history_selected_index)
            .and_then(|entry| entry.id.parse::<i64>().ok())
        else {
            return;
        };
        self.delete_history_entry_by_id(id);
    }

    fn delete_history_entry_by_id(&mut self, id: i64) {
        if crate::runtime_bridge::delete_query_history_entry(id) {
            if self.show_history_overlay {
                self.rebuild_history_overlay();
            }
            self.refresh_ghost_suggestion();
        }
    }

    fn step_history_input(&mut self, older: bool) -> crate::runtime_bridge::SearchFuture {
        if (self.vim_mode && self.vim_normal) || self.show_history_overlay {
            return crate::runtime_bridge::stale_search();
        }
        if older {
            if !self.internal.history_nav.is_active() {
                self.internal.history_draft_expanded = self.internal.keyword_expanded;
            }
            let Some(next) = crate::runtime_bridge::step_query_history_older(
                &mut self.internal.history_nav,
                &self.query,
            ) else {
                return crate::runtime_bridge::stale_search();
            };
            self.internal.keyword_expanded = false;
            self.commit_query_preserving_history_nav(next)
        } else {
            let Some(next) =
                crate::runtime_bridge::step_query_history_newer(&mut self.internal.history_nav)
            else {
                return crate::runtime_bridge::stale_search();
            };
            self.internal.keyword_expanded = if self.internal.history_nav.is_active() {
                false
            } else {
                self.internal.history_draft_expanded
            };
            self.commit_query_preserving_history_nav(next)
        }
    }

    fn accept_ghost_suggestion(&mut self, full: bool) -> crate::runtime_bridge::SearchFuture {
        if self.ghost_suffix.is_empty()
            || self.internal.ghost_full_query.is_empty()
            || (self.vim_mode && self.vim_normal)
            || self.show_history_overlay
        {
            return crate::runtime_bridge::stale_search();
        }
        let target = if full {
            spark_core::AutosuggestEngine::accept_full(&self.query, &self.internal.ghost_full_query)
        } else {
            spark_core::AutosuggestEngine::accept_next_word(
                &self.query,
                &self.internal.ghost_full_query,
            )
        };
        self.internal.keyword_expanded = false;
        self.commit_query(target)
    }

    pub(crate) fn rebuild_history_overlay(&mut self) {
        if !self.show_history_overlay {
            return;
        }
        let now_ms = current_unix_ms();
        let hits = crate::runtime_bridge::search_query_history(
            &self.history_query,
            crate::runtime_bridge::HISTORY_SEARCH_LIMIT,
        );
        let locale = self.effective_locale.clone();
        self.history_entries = hits
            .into_iter()
            .map(|hit| map_history_hit(hit, now_ms, &locale))
            .collect();
        if self.history_entries.is_empty() {
            self.history_selected_index = 0;
        } else if self.history_selected_index >= self.history_entries.len() {
            self.history_selected_index = self.history_entries.len() - 1;
        }
    }
}
