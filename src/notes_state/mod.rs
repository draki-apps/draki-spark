mod actions;
mod cache;
mod editor;
mod preview;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_navigation;
#[cfg(test)]
mod tests_sync;

use spark_core::notes::{
    NoteDocument, NoteSummary, filter_note_summaries, is_conflict_note_filename,
    is_daily_note_filename, unix_now_ms,
};

use super::{NoteRowDisplay, State};
use crate::runtime_bridge::{self as rb, NotesOpenTarget, NotesSyncSnapshot};
use cache::{read_cached_summaries, store_cached_summaries};
use preview::{collect_tag_pills, format_relative_time, parse_preview_blocks};

pub(crate) fn default_state() -> State {
    State {
        effective_locale: "en".to_string(),
        sidebar_collapsed: false,
        always_on_top: true,
        view_mode: "edit".to_string(),
        search_query: String::new(),
        active_tag: String::new(),
        tag_pills: Vec::new(),
        pinned_notes: Vec::new(),
        recent_notes: Vec::new(),
        total_notes_count: 0,
        filtered_notes_count: 0,
        conflict_notes_count: 0,
        active_note_id: String::new(),
        active_note_pinned: false,
        active_note_daily: false,
        active_note_conflict: false,
        editor_title: String::new(),
        editor_content: String::new(),
        editor_dirty: false,
        preview_blocks: Vec::new(),
        word_count: 0,
        char_count: 0,
        completed_tasks: 0,
        total_tasks: 0,
        save_status: "saved".to_string(),
        save_generation: 0,
        summary_cache_epoch: 0,
        confirming_delete: false,
        sync_status: "local".to_string(),
        sync_configured: false,
        sync_conflict_count: 0,
        sync_detail: String::new(),
        status_toast: String::new(),
    }
}

impl State {
    pub(crate) fn do_load_notes(&mut self) {
        self.effective_locale = rb::effective_locale();
        self.always_on_top = rb::notes_always_on_top();
        rb::apply_saved_theme();
        self.apply_sync_snapshot(rb::current_notes_sync_snapshot());
        let target = rb::take_notes_open_target();
        self.refresh_lists_and_apply_target(target);
    }

    pub(crate) fn do_on_summoned(&mut self) {
        self.flush_dirty_draft();
        self.always_on_top = rb::notes_always_on_top();
        let target = rb::take_notes_open_target();
        self.refresh_lists_and_apply_target(target);
    }

    pub(crate) fn do_on_sync_changed(&mut self) {
        self.apply_sync_snapshot(rb::current_notes_sync_snapshot());
        if !self.editor_dirty && self.save_status != "saving" {
            self.refresh_sidebar_preserving_selection();
        }
    }

    pub(crate) fn do_on_config_changed(&mut self) {
        self.apply_sync_snapshot(rb::current_notes_sync_snapshot());
        if !self.editor_dirty && self.save_status != "saving" {
            self.refresh_sidebar_preserving_selection();
        }
    }

    pub(crate) fn do_on_locale_changed(&mut self, payload: String) {
        let trimmed = payload.trim();
        self.effective_locale = if trimmed == "en" || trimmed == "zh-CN" {
            trimmed.to_string()
        } else {
            rb::effective_locale()
        };
        self.filter_sidebar_in_memory();
    }

    pub(crate) fn do_close_notes(&mut self) {
        self.confirming_delete = false;
        self.flush_dirty_draft();
        rb::close_notes();
    }

    pub(crate) fn do_handle_escape(&mut self) {
        if self.confirming_delete {
            self.confirming_delete = false;
            return;
        }
        self.do_close_notes();
    }

    pub(crate) fn do_toggle_sidebar(&mut self) {
        self.sidebar_collapsed = !self.sidebar_collapsed;
    }

    pub(crate) fn do_toggle_always_on_top(&mut self) {
        let next = !self.always_on_top;
        self.always_on_top = rb::set_notes_always_on_top(next);
    }

    pub(crate) fn do_set_view_mode(&mut self, mode: String) {
        if matches!(mode.as_str(), "edit" | "split" | "preview") {
            self.view_mode = mode;
        }
    }

    pub(crate) fn do_cycle_view_mode(&mut self) {
        self.view_mode = match self.view_mode.as_str() {
            "edit" => "split",
            "split" => "preview",
            _ => "edit",
        }
        .to_string();
    }

    pub(crate) fn apply_sync_snapshot(&mut self, snap: NotesSyncSnapshot) {
        self.sync_status = snap.status;
        self.sync_configured = snap.configured;
        self.sync_conflict_count = snap.conflict_count;
        self.sync_detail = snap.detail;
    }

    pub(crate) fn refresh_lists_and_apply_target(&mut self, target: NotesOpenTarget) {
        match target {
            NotesOpenTarget::NewNote => {
                self.search_query.clear();
                self.active_tag.clear();
                self.do_create_note();
            }
            NotesOpenTarget::DailyToday => {
                self.search_query.clear();
                self.active_tag.clear();
                self.do_open_daily_note();
            }
            NotesOpenTarget::NoteId(id) => {
                self.search_query.clear();
                self.active_tag.clear();
                self.refresh_sidebar_lists_only();
                if rb::active_notes_store().get_note(&id).is_ok() {
                    self.load_document_into_editor(&id);
                } else {
                    self.select_first_available_or_clear();
                }
            }
            NotesOpenTarget::Default => {
                self.refresh_sidebar_preserving_selection();
            }
        }
    }

    pub(crate) fn refresh_sidebar_preserving_selection(&mut self) {
        self.refresh_sidebar_lists_only();
        let current = self.active_note_id.clone();
        if !current.is_empty()
            && let Ok(doc) = rb::active_notes_store().get_note(&current)
        {
            if doc.content == self.editor_content && !self.editor_dirty {
                self.active_note_pinned = doc.pinned;
            } else {
                self.apply_loaded_document(&doc);
            }
        } else {
            self.select_first_available_or_clear();
        }
    }

    /// Reads all summaries from disk once, refreshes the in-memory summary cache, and projects
    /// filtered pinned/recent rows without a second disk scan.
    pub(crate) fn refresh_sidebar_lists_only(&mut self) {
        let dir = rb::active_notes_config_dir();
        let store = rb::active_notes_store();
        let all_notes = store.list_notes(None, None).unwrap_or_default();
        self.summary_cache_epoch = store_cached_summaries(dir, all_notes.clone());
        self.apply_summaries_to_sidebar(&all_notes);
    }

    /// Re-filters and re-ranks sidebar rows in memory from the cached summary snapshot
    /// (falling back to a single disk read if the cache has not been populated yet).
    pub(crate) fn filter_sidebar_in_memory(&mut self) {
        let dir = rb::active_notes_config_dir();
        if let Some(cached) = read_cached_summaries(&dir, self.summary_cache_epoch) {
            self.apply_summaries_to_sidebar(&cached);
        } else {
            self.refresh_sidebar_lists_only();
        }
    }

    pub(super) fn apply_summaries_to_sidebar(&mut self, all_notes: &[NoteSummary]) {
        self.total_notes_count = all_notes.len();
        self.conflict_notes_count = all_notes.iter().filter(|n| n.is_conflict).count();
        if !self.active_tag.is_empty()
            && !all_notes.iter().any(|note| {
                note.tags.iter().any(|t| {
                    t.eq_ignore_ascii_case(&self.active_tag)
                        || (t.len() > self.active_tag.len()
                            && t.as_bytes()[self.active_tag.len()] == b'/'
                            && t[..self.active_tag.len()].eq_ignore_ascii_case(&self.active_tag))
                })
            })
        {
            self.active_tag.clear();
        }
        self.tag_pills = collect_tag_pills(all_notes, &self.active_tag);

        let query_opt =
            (!self.search_query.trim().is_empty()).then_some(self.search_query.as_str());
        let tag_opt = (!self.active_tag.trim().is_empty()).then_some(self.active_tag.as_str());
        let filtered = filter_note_summaries(all_notes, query_opt, tag_opt);

        let now_ms = unix_now_ms();
        let locale = self.effective_locale.clone();
        let mut pinned = Vec::new();
        let mut recent = Vec::new();
        for summary in filtered {
            let row = map_note_row(summary, now_ms, &locale);
            if row.pinned {
                pinned.push(row);
            } else {
                recent.push(row);
            }
        }
        self.filtered_notes_count = pinned.len() + recent.len();
        self.pinned_notes = pinned;
        self.recent_notes = recent;
    }

    pub(crate) fn select_first_available_or_clear(&mut self) {
        let next_id = self
            .pinned_notes
            .first()
            .or_else(|| self.recent_notes.first())
            .map(|row| row.id.clone());
        if let Some(id) = next_id {
            self.load_document_into_editor(&id);
        } else {
            self.clear_active_editor();
        }
    }

    pub(crate) fn load_document_into_editor(&mut self, id: &str) {
        let Ok(doc) = rb::active_notes_store().get_note(id) else {
            return;
        };
        self.apply_loaded_document(&doc);
    }

    pub(crate) fn apply_loaded_document(&mut self, doc: &NoteDocument) {
        self.confirming_delete = false;
        self.active_note_id = doc.id.clone();
        self.active_note_pinned = doc.pinned;
        self.active_note_daily = is_daily_note_filename(&doc.id);
        self.active_note_conflict = is_conflict_note_filename(&doc.id);
        self.editor_title = doc.title.clone();
        self.editor_content = doc.content.clone();
        self.editor_dirty = false;
        self.preview_blocks = parse_preview_blocks(&doc.content);
        self.word_count = doc.stats.word_count;
        self.char_count = doc.stats.char_count;
        self.completed_tasks = doc.stats.completed_tasks;
        self.total_tasks = doc.stats.total_tasks();
        self.save_status = "saved".to_string();
    }

    pub(crate) fn clear_active_editor(&mut self) {
        self.confirming_delete = false;
        self.active_note_id.clear();
        self.active_note_pinned = false;
        self.active_note_daily = false;
        self.active_note_conflict = false;
        self.editor_title.clear();
        self.editor_content.clear();
        self.editor_dirty = false;
        self.preview_blocks.clear();
        self.word_count = 0;
        self.char_count = 0;
        self.completed_tasks = 0;
        self.total_tasks = 0;
        self.save_status = "saved".to_string();
    }
}

fn map_note_row(summary: NoteSummary, now_ms: i64, locale: &str) -> NoteRowDisplay {
    let primary_tag = summary
        .tags
        .first()
        .map(|tag| format!("#{tag}"))
        .unwrap_or_default();
    let total_tasks = summary.stats.total_tasks();
    let tasks_badge = if total_tasks > 0 {
        format!("{}/{total_tasks}", summary.stats.completed_tasks)
    } else {
        String::new()
    };
    NoteRowDisplay {
        id: summary.id,
        title: summary.title,
        preview: summary.preview,
        relative_time: format_relative_time(summary.modified_ms, now_ms, locale),
        primary_tag,
        tasks_badge,
        pinned: summary.pinned,
        is_daily: summary.is_daily,
        is_conflict: summary.is_conflict,
    }
}
