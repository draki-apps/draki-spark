use draki_contract::{draki_actions, draki_model};

use crate::engine::{HistoryNavigator, PreviewEngine, PreviewItem};

#[path = "../src/view_actions.rs"]
mod view_actions;
#[path = "../src/view_history.rs"]
mod view_history;
#[path = "../src/view_notes.rs"]
mod view_notes;
#[path = "../src/view_state.rs"]
mod view_state;

#[derive(Debug, Clone, Default)]
pub struct DisplayRow {
    pub id: String,
    pub index_label: String,
    pub title: String,
    pub subtitle: String,
    pub badge: String,
    pub icon_key: String,
    pub swatch_hex: String,
    pub control_kind: String,
    pub control_key: String,
    pub control_on: bool,
    pub control_value: String,
    pub choice_a: String,
    pub choice_b: String,
    pub choice_c: String,
    pub choice_a_payload: String,
    pub choice_b_payload: String,
    pub choice_c_payload: String,
    pub is_pinned: bool,
    pub is_selected: bool,
}

#[derive(Debug, Clone, Default)]
pub struct BreadcrumbDisplay {
    pub label: String,
    pub target_query: String,
}

#[derive(Debug, Clone, Default)]
pub struct ModePillDisplay {
    pub id: String,
    pub label: String,
    pub target_query: String,
    pub active: bool,
}

#[derive(Debug, Clone, Default)]
pub struct FooterChipDisplay {
    pub slot: String,
    pub key: String,
    pub vim_key: String,
    pub label: String,
    pub action: String,
    pub payload: String,
}

#[derive(Debug, Clone, Default)]
pub struct PluginDisplay {
    pub id: String,
    pub name: String,
    pub trigger: String,
    pub category: String,
    pub description: String,
    pub enabled: bool,
}

#[derive(Debug, Clone, Default)]
pub struct HistoryHitDisplay {
    pub id: String,
    pub query: String,
    pub category: String,
    pub match_badge: String,
    pub count_label: String,
    pub age_label: String,
    pub is_selected: bool,
    pub s0: String,
    pub m0: String,
    pub s1: String,
    pub m1: String,
    pub s2: String,
    pub m2: String,
    pub s3: String,
    pub m3: String,
    pub s4: String,
}

#[derive(Debug, Clone, Default)]
pub struct NoteCardDisplay {
    pub id: String,
    pub slug: String,
    pub title: String,
    pub snippet: String,
    pub primary_tag: String,
    pub updated_label: String,
    pub pinned: bool,
    pub tasks_badge: String,
    pub is_active: bool,
}

#[derive(Debug, Clone, Default)]
pub struct NoteTagChipDisplay {
    pub tag: String,
    pub count_label: String,
    pub active: bool,
}

#[derive(Debug, Clone, Default)]
pub struct NoteBlockDisplay {
    pub key: String,
    pub is_task: bool,
    pub checked: bool,
    pub indent_level: usize,
    pub toggle_payload: String,
    pub text: String,
    pub markdown: String,
}

#[draki_model]
#[derive(Debug, Clone)]
pub struct State {
    pub query: String,
    pub context_app: String,
    pub trigger_key: String,
    pub trigger_label: String,
    pub placeholder: String,
    pub selected_idx: usize,
    pub items: Vec<DisplayRow>,
    pub breadcrumbs: Vec<BreadcrumbDisplay>,
    pub mode_pills: Vec<ModePillDisplay>,
    pub has_mode_pills: bool,
    pub mode_count_label: String,
    pub footer_chips: Vec<FooterChipDisplay>,
    pub plugins: Vec<PluginDisplay>,
    pub preview_title: String,
    pub preview_subtitle: String,
    pub preview_body: String,
    pub preview_swatch: String,
    pub result_count_label: String,
    pub toast: String,
    pub dark_mode: bool,
    pub selected_is_dark_control: bool,
    pub vim_mode: bool,
    pub vim_normal: bool,
    pub show_settings: bool,
    pub settings_tab: String,
    pub ghost_suffix: String,
    pub ghost_full_query: String,
    pub has_ghost: bool,
    pub history_cycling: bool,
    pub history_pos_label: String,
    pub show_history_search: bool,
    pub history_search_query: String,
    pub history_restore_query: String,
    pub history_selected_idx: usize,
    pub history_hits: Vec<HistoryHitDisplay>,
    pub history_count_label: String,
    pub history_preview_query: String,
    pub history_preview_meta: String,
    pub history_preview_summary: String,
    pub preview_note_id: String,
    pub preview_note_pinned: bool,
    pub preview_note_tasks_label: String,
    pub preview_note_blocks: Vec<NoteBlockDisplay>,
    pub show_notes_drawer: bool,
    pub notes_filter_query: String,
    pub notes_active_tag: String,
    pub notes_view_mode: String,
    pub notes_quick_input: String,
    pub active_note_id: String,
    pub active_note_slug: String,
    pub active_note_title: String,
    pub active_note_tags_label: String,
    pub active_note_updated: String,
    pub active_note_pinned: bool,
    pub active_note_raw: String,
    pub active_note_blocks: Vec<NoteBlockDisplay>,
    pub active_note_words_label: String,
    pub active_note_tasks_label: String,
    pub note_tag_chips: Vec<NoteTagChipDisplay>,
    pub pinned_notes: Vec<NoteCardDisplay>,
    pub recent_notes: Vec<NoteCardDisplay>,
    pub notes_total_label: String,
    pub webdav_status: String,
    pub webdav_label: String,
    engine: PreviewEngine,
    raw_items: Vec<PreviewItem>,
    history_nav: HistoryNavigator,
}

impl Default for State {
    fn default() -> Self {
        Self::new_default()
    }
}

#[draki_actions]
impl State {
    pub fn set_query(&mut self, value: String) {
        self.do_set_query(value);
    }
    pub fn clear_query(&mut self) {
        self.do_clear_query();
    }
    pub fn run_preset(&mut self, preset: String) {
        self.do_run_preset(preset);
    }
    pub fn set_context(&mut self, app: String) {
        self.do_set_context(app);
    }
    pub fn reset_preview(&mut self) {
        self.do_reset_preview();
    }
    pub fn select_mode(&mut self, mode_id: String) {
        self.do_select_mode(mode_id);
    }
    pub fn cycle_mode_next(&mut self) {
        self.step_mode(1);
    }
    pub fn cycle_mode_prev(&mut self) {
        self.step_mode(-1);
    }
    pub fn select_by_id(&mut self, id: String) {
        self.do_select_by_id(id);
    }
    pub fn move_down(&mut self) {
        self.do_move_down();
    }
    pub fn move_up(&mut self) {
        self.do_move_up();
    }
    pub fn confirm_selected(&mut self) {
        self.activate_item(self.selected_idx);
    }
    pub fn open_breadcrumb(&mut self, target_query: String) {
        self.do_open_breadcrumb(target_query);
    }
    pub fn run_footer_slot(&mut self, slot: String) {
        self.do_run_footer_slot(slot);
    }
    pub fn toggle_control(&mut self, control_key: String) {
        self.do_toggle_control(control_key);
    }
    pub fn choose_control(&mut self, encoded: String) {
        self.do_choose_control(encoded);
    }
    pub fn toggle_theme(&mut self) {
        self.do_toggle_theme();
    }
    pub fn toggle_settings(&mut self) {
        self.do_toggle_settings();
    }
    pub fn set_settings_tab(&mut self, tab: String) {
        self.settings_tab = tab;
    }
    pub fn toggle_plugin(&mut self, plugin_id: String) {
        self.do_toggle_plugin(plugin_id);
    }
    pub fn toggle_vim_mode(&mut self) {
        self.do_toggle_vim_mode();
    }
    pub fn enter_normal(&mut self) {
        self.do_enter_normal();
    }
    pub fn enter_insert(&mut self) {
        self.do_enter_insert();
    }
    pub fn leap_row(&mut self, num: String) {
        self.do_leap_row(num);
    }
    pub fn vim_footer_letter(&mut self, slot: String) {
        self.do_vim_footer_letter(slot);
    }
    pub fn vim_space(&mut self) {
        self.do_vim_space();
    }
    pub fn accept_ghost(&mut self) {
        self.do_accept_ghost();
    }
    pub fn accept_ghost_word(&mut self) {
        self.do_accept_ghost_word();
    }
    pub fn history_prev(&mut self) {
        self.do_history_prev();
    }
    pub fn history_next(&mut self) {
        self.do_history_next();
    }
    pub fn open_history_search(&mut self) {
        self.do_open_history_search();
    }
    pub fn close_history_restore(&mut self) {
        self.do_close_history_restore();
    }
    pub fn set_history_search_query(&mut self, query: String) {
        self.do_set_history_search_query(query);
    }
    pub fn history_move_down(&mut self) {
        self.do_history_move(1);
    }
    pub fn history_move_up(&mut self) {
        self.do_history_move(-1);
    }
    pub fn history_select_id(&mut self, id: String) {
        self.do_history_select_id(id);
    }
    pub fn history_confirm(&mut self) {
        self.do_history_confirm();
    }
    pub fn toggle_notes_drawer(&mut self) {
        self.do_toggle_notes_drawer();
    }
    pub fn open_notes_for_active(&mut self) {
        self.do_open_notes_for_active();
    }
    pub fn close_notes_drawer(&mut self) {
        self.show_notes_drawer = false;
    }
    pub fn select_note(&mut self, note_id: String) {
        self.do_select_note(note_id);
    }
    pub fn set_notes_filter(&mut self, query: String) {
        self.do_set_notes_filter(query);
    }
    pub fn toggle_notes_tag(&mut self, tag: String) {
        self.do_toggle_notes_tag(tag);
    }
    pub fn apply_launcher_note_tag(&mut self, tag: String) {
        self.do_apply_launcher_note_tag(tag);
    }
    pub fn clear_notes_filters(&mut self) {
        self.do_clear_notes_filters();
    }
    pub fn set_notes_view_mode(&mut self, mode: String) {
        self.notes_view_mode = mode;
    }
    pub fn toggle_pin_note(&mut self, note_id: String) {
        self.do_toggle_pin_note(note_id);
    }
    pub fn toggle_note_task(&mut self, encoded: String) {
        self.do_toggle_note_task(encoded);
    }
    pub fn set_notes_quick_input(&mut self, value: String) {
        self.notes_quick_input = value;
    }
    pub fn submit_notes_quick_task(&mut self) {
        self.do_submit_notes_quick_task();
    }
    pub fn create_demo_note(&mut self) {
        self.do_create_demo_note();
    }
    pub fn copy_active_note(&mut self) {
        self.do_copy_active_note();
    }
    pub fn sync_webdav_now(&mut self) {
        self.do_sync_webdav_now();
    }
}
