use draki_contract::{draki_actions, draki_model};

#[path = "../../src/notes_state/mod.rs"]
mod notes_state;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NoteRowDisplay {
    pub id: String,
    pub title: String,
    pub preview: String,
    pub relative_time: String,
    pub primary_tag: String,
    pub tasks_badge: String,
    pub pinned: bool,
    pub is_daily: bool,
    pub is_conflict: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TagPillDisplay {
    pub tag: String,
    pub label: String,
    pub count: usize,
    pub active: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PreviewBlockDisplay {
    pub key: String,
    pub is_task: bool,
    pub line_index: usize,
    pub checked: bool,
    pub indent_level: usize,
    pub text: String,
    pub markdown: String,
}

#[draki_model]
#[derive(Debug)]
pub struct State {
    pub effective_locale: String,
    pub sidebar_collapsed: bool,
    pub always_on_top: bool,
    pub view_mode: String,
    pub search_query: String,
    pub active_tag: String,
    pub tag_pills: Vec<TagPillDisplay>,
    pub pinned_notes: Vec<NoteRowDisplay>,
    pub recent_notes: Vec<NoteRowDisplay>,
    pub total_notes_count: usize,
    pub filtered_notes_count: usize,
    pub conflict_notes_count: usize,
    pub active_note_id: String,
    pub active_note_pinned: bool,
    pub active_note_daily: bool,
    pub active_note_conflict: bool,
    pub editor_title: String,
    pub editor_content: String,
    pub editor_dirty: bool,
    pub preview_blocks: Vec<PreviewBlockDisplay>,
    pub word_count: usize,
    pub char_count: usize,
    pub completed_tasks: usize,
    pub total_tasks: usize,
    pub save_status: String,
    pub save_generation: u64,
    pub summary_cache_epoch: u64,
    pub confirming_delete: bool,
    pub sync_status: String,
    pub sync_configured: bool,
    pub sync_conflict_count: usize,
    pub sync_detail: String,
    pub status_toast: String,
}

impl Default for State {
    fn default() -> Self {
        notes_state::default_state()
    }
}

#[draki_actions]
impl State {
    #[draki(on_mount)]
    pub fn load_notes(&mut self) {
        self.do_load_notes()
    }

    #[draki(on_plugin_event = "spark-notes:summoned")]
    pub fn on_summoned(&mut self) {
        self.do_on_summoned()
    }

    #[draki(on_plugin_event = "spark-notes:sync-changed")]
    pub fn on_sync_changed(&mut self) {
        self.do_on_sync_changed()
    }

    #[draki(on_plugin_event = "spark-host:locale-changed")]
    pub fn on_locale_changed(&mut self, payload: String) {
        self.do_on_locale_changed(payload)
    }

    #[draki(on_plugin_event = "spark-host:config-changed")]
    pub fn on_config_changed(&mut self) {
        self.do_on_config_changed()
    }

    pub fn close_notes(&mut self) {
        self.do_close_notes()
    }

    pub fn handle_escape(&mut self) {
        self.do_handle_escape()
    }

    pub fn toggle_sidebar(&mut self) {
        self.do_toggle_sidebar()
    }

    pub fn toggle_always_on_top(&mut self) {
        self.do_toggle_always_on_top()
    }

    pub fn set_view_mode(&mut self, mode: String) {
        self.do_set_view_mode(mode)
    }

    pub fn cycle_view_mode(&mut self) {
        self.do_cycle_view_mode()
    }

    pub fn set_search_query(&mut self, query: String) {
        self.do_set_search_query(query)
    }

    pub fn clear_filters(&mut self) {
        self.do_clear_filters()
    }

    pub fn toggle_tag_filter(&mut self, tag: String) {
        self.do_toggle_tag_filter(tag)
    }

    pub fn select_note(&mut self, id: String) {
        self.do_select_note(id)
    }

    pub fn select_next_note(&mut self) {
        self.do_select_next_note()
    }

    pub fn select_prev_note(&mut self) {
        self.do_select_prev_note()
    }

    pub fn focus_first_conflict(&mut self) {
        self.do_focus_first_conflict()
    }

    pub fn create_note(&mut self) {
        self.do_create_note()
    }

    pub fn open_daily_note(&mut self) {
        self.do_open_daily_note()
    }

    pub fn open_scratchpad(&mut self) {
        self.do_open_scratchpad()
    }

    pub fn toggle_pin_active(&mut self) {
        self.do_toggle_pin_active()
    }

    pub fn toggle_pin_note(&mut self, id: String) {
        self.do_toggle_pin_note(id)
    }

    pub fn save_now(&mut self) {
        self.do_save_now()
    }

    #[draki(then = "apply_save_outcome")]
    pub fn on_editor_change(&mut self, content: String) -> crate::runtime_bridge::NotesSaveFuture {
        self.do_on_editor_change(content)
    }

    #[draki(then = "apply_save_outcome")]
    pub fn on_title_change(&mut self, title: String) -> crate::runtime_bridge::NotesSaveFuture {
        self.do_on_title_change(title)
    }

    pub fn apply_save_outcome(&mut self, outcome: crate::runtime_bridge::NotesSaveOutcome) {
        self.do_apply_save_outcome(outcome)
    }

    pub fn toggle_checklist_line(&mut self, line_index: usize) {
        self.do_toggle_checklist_line(line_index)
    }

    pub fn copy_markdown(&mut self) {
        self.do_copy_markdown()
    }

    pub fn request_delete(&mut self) {
        self.do_request_delete()
    }

    pub fn cancel_delete(&mut self) {
        self.do_cancel_delete()
    }

    pub fn confirm_delete(&mut self) {
        self.do_confirm_delete()
    }

    pub fn open_markdown_link(&mut self, url: String) {
        self.do_open_markdown_link(url)
    }

    #[draki(then = "apply_sync_feedback")]
    pub fn sync_now(&mut self) -> crate::runtime_bridge::NotesSyncFuture {
        self.do_sync_now()
    }

    pub fn apply_sync_feedback(&mut self, feedback: crate::runtime_bridge::NotesSyncFeedback) {
        self.do_apply_sync_feedback(feedback)
    }

    pub fn open_sync_settings(&mut self) {
        self.do_open_sync_settings()
    }
}
