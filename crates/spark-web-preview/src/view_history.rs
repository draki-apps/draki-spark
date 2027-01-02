use super::{HistoryHitDisplay, State};
use crate::engine::accept_next_ghost_word;

impl State {
    pub(super) fn reset_history_nav(&mut self) {
        self.history_nav.reset();
        self.history_cycling = false;
        self.history_pos_label.clear();
    }

    pub(super) fn sync_ghost(&mut self) {
        if let Some((suffix, full)) = self.engine.history.suggest_ghost(&self.query) {
            self.ghost_suffix = suffix;
            self.ghost_full_query = full;
            self.has_ghost = true;
        } else {
            self.ghost_suffix.clear();
            self.ghost_full_query.clear();
            self.has_ghost = false;
        }
    }

    pub(super) fn do_accept_ghost(&mut self) {
        if !self.has_ghost || self.ghost_full_query.is_empty() {
            return;
        }
        let accepted = self.ghost_full_query.clone();
        self.vim_normal = false;
        self.reset_history_nav();
        self.query = accepted.clone();
        self.selected_idx = 0;
        self.toast = format!("Accepted ghost autosuggestion -> `{accepted}` (Ctrl+E)");
        self.refresh();
    }

    pub(super) fn do_accept_ghost_word(&mut self) {
        if !self.has_ghost || self.ghost_full_query.is_empty() {
            return;
        }
        let next = accept_next_ghost_word(&self.query, &self.ghost_full_query);
        if next == self.query {
            return;
        }
        self.vim_normal = false;
        self.reset_history_nav();
        self.query = next.clone();
        self.selected_idx = 0;
        self.toast = format!("Accepted word -> `{next}`");
        self.refresh();
    }

    pub(super) fn do_history_prev(&mut self) {
        self.vim_normal = false;
        let current = self.query.clone();
        if let Some((next_query, pos, total)) =
            self.history_nav.step_older(&current, &self.engine.history)
        {
            self.query = next_query.clone();
            self.history_cycling = true;
            self.history_pos_label = format!("{pos}/{total}");
            self.selected_idx = 0;
            self.toast = format!("History {pos}/{total} (Alt+Up/Down · draft preserved)");
            self.refresh();
        } else {
            self.toast = "No older matching query in history".to_string();
        }
    }

    pub(super) fn do_history_next(&mut self) {
        self.vim_normal = false;
        if let Some((next_query, pos_opt)) = self.history_nav.step_newer(&self.engine.history) {
            self.query = next_query.clone();
            self.selected_idx = 0;
            if let Some((pos, total)) = pos_opt {
                self.history_cycling = true;
                self.history_pos_label = format!("{pos}/{total}");
                self.toast = format!("History {pos}/{total} (Alt+Down)");
            } else {
                self.history_cycling = false;
                self.history_pos_label.clear();
                self.toast = if next_query.is_empty() {
                    "Restored empty draft query".to_string()
                } else {
                    format!("Restored draft query `{next_query}`")
                };
            }
            self.refresh();
        }
    }

    pub(super) fn do_open_history_search(&mut self) {
        if self.show_history_search {
            self.do_history_move(1);
            return;
        }
        self.show_settings = false;
        self.show_notes_drawer = false;
        self.vim_normal = false;
        self.history_restore_query = self.query.clone();
        self.history_search_query.clear();
        self.history_selected_idx = 0;
        self.show_history_search = true;
        self.sync_history_hits();
        self.toast = "Ctrl+R Reverse History Search · Esc restores previous draft".to_string();
    }

    pub(super) fn do_close_history_restore(&mut self) {
        if !self.show_history_search {
            return;
        }
        self.show_history_search = false;
        self.reset_history_nav();
        self.query = self.history_restore_query.clone();
        self.selected_idx = 0;
        self.toast = if self.query.is_empty() {
            "Closed Ctrl+R · Restored empty draft".to_string()
        } else {
            format!("Closed Ctrl+R · Restored `{}`", self.query)
        };
        self.refresh();
    }

    pub(super) fn do_set_history_search_query(&mut self, query: String) {
        self.history_search_query = query;
        self.history_selected_idx = 0;
        self.sync_history_hits();
    }

    pub(super) fn do_history_move(&mut self, delta: isize) {
        let len = self.history_hits.len();
        if len == 0 {
            return;
        }
        let next = (self.history_selected_idx as isize + delta).clamp(0, (len - 1) as isize);
        self.history_selected_idx = next as usize;
        self.sync_history_hits();
    }

    pub(super) fn do_history_select_id(&mut self, id: String) {
        if let Some(pos) = self.history_hits.iter().position(|h| h.id == id) {
            if self.history_selected_idx == pos {
                self.do_history_confirm();
            } else {
                self.history_selected_idx = pos;
                self.sync_history_hits();
            }
        }
    }

    pub(super) fn do_history_confirm(&mut self) {
        let Some(hit) = self.history_hits.get(self.history_selected_idx).cloned() else {
            self.do_close_history_restore();
            return;
        };
        self.show_history_search = false;
        self.vim_normal = false;
        self.reset_history_nav();
        self.query = hit.query.clone();
        self.selected_idx = 0;
        self.toast = format!("Loaded `{}` from Ctrl+R history", hit.query);
        self.refresh();
    }

    pub(super) fn sync_history_hits(&mut self) {
        let hits = self.engine.history.search(&self.history_search_query, 16);
        if hits.is_empty() {
            self.history_selected_idx = 0;
        } else if self.history_selected_idx >= hits.len() {
            self.history_selected_idx = hits.len() - 1;
        }
        let total = self.engine.history.len();
        self.history_count_label = format!("{}/{total} matches", hits.len());

        if let Some(sel) = hits.get(self.history_selected_idx) {
            self.history_preview_query = sel.entry.query.clone();
            self.history_preview_meta = format!(
                "{} · {} Match · Executed {}x · {}",
                sel.entry.category,
                sel.tier.badge(),
                sel.entry.use_count,
                sel.entry.age_label
            );
            self.history_preview_summary = sel.entry.summary.clone();
        } else {
            self.history_preview_query = "No matching history entry".to_string();
            self.history_preview_meta = "Try a shorter subsequence or press Esc".to_string();
            self.history_preview_summary =
                "Press Esc to cancel and restore your original query draft untouched.".to_string();
        }

        self.history_hits = hits
            .into_iter()
            .enumerate()
            .map(|(idx, h)| HistoryHitDisplay {
                id: h.entry.id.to_string(),
                query: h.entry.query,
                category: h.entry.category,
                match_badge: h.tier.badge().to_string(),
                count_label: format!("{}x", h.entry.use_count),
                age_label: h.entry.age_label,
                is_selected: idx == self.history_selected_idx,
                s0: h.spans.s0,
                m0: h.spans.m0,
                s1: h.spans.s1,
                m1: h.spans.m1,
                s2: h.spans.s2,
                m2: h.spans.m2,
                s3: h.spans.s3,
                m3: h.spans.m3,
                s4: h.spans.s4,
            })
            .collect();
    }
}
