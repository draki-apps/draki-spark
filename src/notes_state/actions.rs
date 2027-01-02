use spark_core::notes::SCRATCHPAD_NOTE_ID;

use super::super::State;
use crate::runtime_bridge as rb;

impl State {
    pub(crate) fn do_set_search_query(&mut self, query: String) {
        self.search_query = query;
        self.filter_sidebar_in_memory();
    }

    pub(crate) fn do_clear_filters(&mut self) {
        self.search_query.clear();
        self.active_tag.clear();
        self.filter_sidebar_in_memory();
        if self.active_note_id.is_empty() {
            self.select_first_available_or_clear();
        }
    }

    pub(crate) fn do_toggle_tag_filter(&mut self, tag: String) {
        let normalized = tag.trim().trim_start_matches('#').to_ascii_lowercase();
        if self.active_tag.eq_ignore_ascii_case(&normalized) {
            self.active_tag.clear();
        } else {
            self.active_tag = normalized;
        }
        self.filter_sidebar_in_memory();
    }

    pub(crate) fn do_select_note(&mut self, id: String) {
        if id == self.active_note_id {
            self.confirming_delete = false;
            return;
        }
        self.flush_dirty_draft();
        self.load_document_into_editor(&id);
        self.status_toast.clear();
    }

    pub(crate) fn do_select_next_note(&mut self) {
        self.step_visible_note(true);
    }

    pub(crate) fn do_select_prev_note(&mut self) {
        self.step_visible_note(false);
    }

    fn step_visible_note(&mut self, forward: bool) {
        let visible_ids: Vec<String> = self
            .pinned_notes
            .iter()
            .chain(self.recent_notes.iter())
            .map(|row| row.id.clone())
            .collect();
        if visible_ids.is_empty() {
            return;
        }
        let target_idx = match visible_ids.iter().position(|id| id == &self.active_note_id) {
            Some(idx) if visible_ids.len() == 1 => {
                self.confirming_delete = false;
                let _ = idx;
                return;
            }
            Some(idx) if forward => (idx + 1) % visible_ids.len(),
            Some(0) => visible_ids.len() - 1,
            Some(idx) => idx - 1,
            None if forward => 0,
            None => visible_ids.len() - 1,
        };
        if let Some(target_id) = visible_ids.into_iter().nth(target_idx) {
            self.do_select_note(target_id);
        }
    }

    /// Jumps to the first (or next) `.conflict-*.md` note so users can resolve WebDAV conflicts
    /// directly from the status bar indicator.
    pub(crate) fn do_focus_first_conflict(&mut self) {
        self.flush_dirty_draft();
        if let Some(next_id) = self.find_next_visible_conflict() {
            self.do_select_note(next_id);
            return;
        }
        if !self.search_query.is_empty() || !self.active_tag.is_empty() {
            self.search_query.clear();
            self.active_tag.clear();
            self.filter_sidebar_in_memory();
            if let Some(next_id) = self.find_next_visible_conflict() {
                self.do_select_note(next_id);
            }
        }
    }

    fn find_next_visible_conflict(&self) -> Option<String> {
        let conflicts: Vec<&str> = self
            .pinned_notes
            .iter()
            .chain(self.recent_notes.iter())
            .filter(|row| row.is_conflict)
            .map(|row| row.id.as_str())
            .collect();
        if conflicts.is_empty() {
            return None;
        }
        let next_idx = conflicts
            .iter()
            .position(|id| *id == self.active_note_id)
            .map_or(0, |idx| (idx + 1) % conflicts.len());
        Some(conflicts[next_idx].to_string())
    }

    pub(crate) fn do_save_now(&mut self) {
        self.flush_dirty_draft();
    }

    pub(crate) fn do_create_note(&mut self) {
        self.flush_dirty_draft();
        let default_title = if self.is_zh() {
            "无标题笔记"
        } else {
            "Untitled Note"
        };
        match rb::active_notes_store().create_note(Some(default_title), "") {
            Ok(doc) => {
                self.active_tag.clear();
                self.search_query.clear();
                if self.view_mode == "preview" {
                    self.view_mode = "edit".to_string();
                }
                self.apply_loaded_document(&doc);
                self.refresh_sidebar_lists_only();
                self.apply_sync_snapshot(rb::notify_notes_mutated());
                self.status_toast.clear();
            }
            Err(err) => {
                self.status_toast = format!("Could not create note: {err}");
            }
        }
    }

    pub(crate) fn do_open_daily_note(&mut self) {
        self.flush_dirty_draft();
        let date_ymd = rb::today_date_ymd();
        self.open_daily_note_for_date(&date_ymd);
    }

    pub(crate) fn open_daily_note_for_date(&mut self, date_ymd: &str) {
        self.flush_dirty_draft();
        let existed = rb::active_notes_store()
            .get_note(&format!("{date_ymd}.md"))
            .is_ok();
        match rb::active_notes_store().create_or_open_daily_note(date_ymd) {
            Ok(doc) => {
                self.active_tag.clear();
                self.search_query.clear();
                self.apply_loaded_document(&doc);
                self.refresh_sidebar_lists_only();
                if !existed {
                    self.apply_sync_snapshot(rb::notify_notes_mutated());
                }
                self.status_toast.clear();
            }
            Err(err) => {
                self.status_toast = format!("Could not open daily note: {err}");
            }
        }
    }

    pub(crate) fn do_open_scratchpad(&mut self) {
        self.flush_dirty_draft();
        let store = rb::active_notes_store();
        let doc_res = match store.get_note(SCRATCHPAD_NOTE_ID) {
            Ok(existing) => Ok((existing, false)),
            Err(_) => store
                .save_note(SCRATCHPAD_NOTE_ID, "# Scratchpad\n\n")
                .map(|created| (created, true)),
        };
        match doc_res {
            Ok((doc, created)) => {
                self.active_tag.clear();
                self.search_query.clear();
                self.apply_loaded_document(&doc);
                self.refresh_sidebar_lists_only();
                if created {
                    self.apply_sync_snapshot(rb::notify_notes_mutated());
                }
            }
            Err(err) => {
                self.status_toast = format!("Could not open scratchpad: {err}");
            }
        }
    }

    pub(crate) fn do_toggle_pin_active(&mut self) {
        if self.active_note_id.is_empty() {
            return;
        }
        let id = self.active_note_id.clone();
        self.do_toggle_pin_note(id);
    }

    pub(crate) fn do_toggle_pin_note(&mut self, id: String) {
        self.flush_dirty_draft();
        match rb::active_notes_store().toggle_pin(&id) {
            Ok(pinned) => {
                if self.active_note_id == id {
                    self.active_note_pinned = pinned;
                }
                self.refresh_sidebar_lists_only();
                self.apply_sync_snapshot(rb::notify_notes_mutated());
            }
            Err(err) => {
                self.status_toast = format!("Could not update pin: {err}");
            }
        }
    }

    pub(crate) fn do_copy_markdown(&mut self) {
        if self.active_note_id.is_empty() && self.editor_content.is_empty() {
            return;
        }
        match rb::copy_text(&self.editor_content) {
            Ok(()) => {
                self.status_toast = if self.is_zh() {
                    "已复制 Markdown".to_string()
                } else {
                    "Copied Markdown".to_string()
                };
            }
            Err(err) => {
                self.status_toast = format!("Copy failed: {err}");
            }
        }
    }

    pub(crate) fn do_request_delete(&mut self) {
        if !self.active_note_id.is_empty() {
            self.confirming_delete = true;
        }
    }

    pub(crate) fn do_cancel_delete(&mut self) {
        self.confirming_delete = false;
    }

    pub(crate) fn do_confirm_delete(&mut self) {
        let id = self.active_note_id.clone();
        self.confirming_delete = false;
        if id.is_empty() {
            return;
        }
        // Cancel any pending debounced write for the note being deleted so a 300ms timer
        // cannot resurrect the deleted file after removal.
        if self.editor_dirty || self.save_status == "saving" {
            let _ = rb::save_note_now("", "");
        }
        self.save_generation = self.save_generation.saturating_add(1);
        self.editor_dirty = false;
        self.save_status = "saved".to_string();
        match rb::active_notes_store().delete_note(&id) {
            Ok(()) => {
                self.refresh_sidebar_lists_only();
                self.select_first_available_or_clear();
                self.apply_sync_snapshot(rb::notify_notes_mutated());
                self.status_toast = if self.is_zh() {
                    "已删除笔记".to_string()
                } else {
                    "Note deleted".to_string()
                };
            }
            Err(err) => {
                self.status_toast = format!("Could not delete note: {err}");
            }
        }
    }

    pub(crate) fn do_open_markdown_link(&mut self, url: String) {
        let trimmed = url.trim();
        if trimmed.starts_with("https://") || trimmed.starts_with("http://") {
            rb::open_external_url(trimmed);
        }
    }

    pub(crate) fn do_sync_now(&mut self) -> rb::NotesSyncFuture {
        self.flush_dirty_draft();
        let snap = rb::current_notes_sync_snapshot();
        if !snap.configured {
            rb::open_settings_sync_tab();
            let msg = if self.is_zh() {
                "请在设置 → 同步中配置 WebDAV".to_string()
            } else {
                "Configure WebDAV in Settings → Sync".to_string()
            };
            self.status_toast = msg.clone();
            return Box::pin(async move {
                rb::NotesSyncFeedback {
                    ok: false,
                    message: msg,
                    snapshot: snap,
                }
            });
        }
        self.sync_status = "syncing".to_string();
        rb::sync_notes_now_async()
    }

    pub(crate) fn do_apply_sync_feedback(&mut self, feedback: rb::NotesSyncFeedback) {
        self.apply_sync_snapshot(feedback.snapshot);
        if feedback.ok {
            self.refresh_sidebar_preserving_selection();
        }
        if !feedback.message.is_empty() {
            self.status_toast = feedback.message;
        }
    }

    pub(crate) fn do_open_sync_settings(&mut self) {
        self.flush_dirty_draft();
        rb::open_settings_sync_tab();
    }

    pub(crate) fn is_zh(&self) -> bool {
        self.effective_locale.eq_ignore_ascii_case("zh-CN")
    }
}
