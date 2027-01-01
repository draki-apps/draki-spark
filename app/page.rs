use crate::runtime_bridge as rb;
use draki_contract::{draki_actions, draki_model};

#[path = "../src/launcher_state/mod.rs"]
mod launcher_state;

#[derive(Debug, Clone, Default)]
pub struct DisplayItem {
    pub id: String,
    pub title: String,
    pub subtitle: String,
    pub kind: String,
    pub icon_key: String,
    pub icon_path: String,
    pub icon_category: String,
    pub badge: String,
    pub swatch: String,
    pub path: String,
    pub preview_text: String,
    pub autocomplete: String,
    pub primary_action: String,
    pub can_reveal: bool,
    pub can_copy_path: bool,
    pub secondary_actions: Vec<SecondaryActionDisplay>,
    pub control_kind: String,
    pub control_checked: bool,
    pub control_value: String,
    pub control_options: Vec<ControlChoiceDisplay>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SecondaryActionDisplay {
    pub id: String,
    pub label: String,
    pub shortcut_hint: String,
    pub icon_key: String,
    pub icon_path: String,
    pub tooltip: String,
    pub letter: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ControlChoiceDisplay {
    pub value: String,
    pub label: String,
}

#[derive(Debug, Clone, Default)]
pub struct PathBreadcrumbDisplay {
    pub label: String,
    pub path: String,
}

#[derive(Debug, Clone, Default)]
pub struct PreviewDirEntryDisplay {
    pub name: String,
    pub path: String,
    pub is_dir: bool,
    pub meta: String,
    pub icon_category: String,
    pub leap_key: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ModePillDisplay {
    pub id: String,
    pub label: String,
    pub active: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct QueryToggleDisplay {
    pub id: String,
    pub label: String,
    pub tooltip: String,
    pub leap_key: String,
    pub enabled: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DrawerActionDisplay {
    pub label: String,
    pub hint: String,
    pub kind: String,
    pub plugin_id: String,
    pub action_id: String,
    pub payload: String,
    pub entry_id: String,
}

#[draki_model]
#[derive(Debug)]
pub struct State {
    pub query: String,
    pub query_input: String,
    pub trigger_kind: String,
    pub trigger_label: String,
    pub trigger_icon_key: String,
    pub trigger_tone: String,
    pub trigger_placeholder: String,
    pub items: Vec<DisplayItem>,
    pub selected_index: usize,
    pub selected_path: String,
    pub selected_kind: String,
    pub selected_primary_label: String,
    pub selected_can_preview: bool,
    pub selected_actions: Vec<SecondaryActionDisplay>,
    pub can_preview_right: bool,
    pub can_drill_right: bool,
    pub can_step_left: bool,
    pub preview_open: bool,
    pub preview_loading: bool,
    pub preview_path: String,
    pub preview_name: String,
    pub preview_kind: String,
    pub preview_icon_category: String,
    pub preview_language: String,
    pub preview_summary: String,
    pub preview_markdown: String,
    pub preview_truncated: bool,
    pub preview_entries: Vec<PreviewDirEntryDisplay>,
    pub preview_image_path: String,
    pub preview_width: u32,
    pub preview_height: u32,
    pub preview_page: u32,
    pub preview_page_count: u32,
    pub preview_duration_label: String,
    pub can_quick_look: bool,
    pub path_breadcrumbs: Vec<PathBreadcrumbDisplay>,
    pub searching: bool,
    pub status_toast: String,
    pub show_onboarding: bool,
    pub active_hotkey: String,
    pub spotlight_conflict: bool,
    pub spotlight_disabled_by_spark: bool,
    pub hotkey_guidance: String,
    pub effective_locale: String,
    pub buffer_count: usize,
    pub vim_mode: bool,
    pub vim_normal: bool,
    pub show_cheatsheet: bool,
    pub visible_first_index: usize,
    pub show_snippet_fill: bool,
    pub snippet_fill_name: String,
    pub snippet_fill_preview: String,
    pub snippet_fill_count: usize,
    pub snip_label_0: String,
    pub snip_value_0: String,
    pub snip_label_1: String,
    pub snip_value_1: String,
    pub snip_label_2: String,
    pub snip_value_2: String,
    pub snip_label_3: String,
    pub snip_value_3: String,
    pub snip_label_4: String,
    pub snip_value_4: String,
    pub snip_label_5: String,
    pub snip_value_5: String,
    pub mode_pills: Vec<ModePillDisplay>,
    pub context_path_pill: String,
    pub query_toggles: Vec<QueryToggleDisplay>,
    pub show_action_drawer: bool,
    pub action_drawer_query: String,
    pub action_drawer_index: usize,
    pub drawer_actions: Vec<DrawerActionDisplay>,
    internal: launcher_state::InternalState,
}

impl Default for State {
    fn default() -> Self {
        launcher_state::default_state()
    }
}

#[draki_actions]
#[rustfmt::skip]
impl State {
    #[draki(on_mount, then = "apply_bootstrap")]
    pub fn init_runtime(&mut self) -> crate::runtime_bridge::BootstrapFuture { self.do_init_runtime() }
    pub fn apply_bootstrap(&mut self, snapshot: crate::runtime_bridge::BootstrapSnapshot) { self.do_apply_bootstrap(snapshot) }
    #[draki(then = "apply_search_results")]
    pub fn open_clipboard(&mut self) -> crate::runtime_bridge::SearchFuture { self.do_open_clipboard() }
    #[draki(
        on_plugin_event = "spark-host:refresh-summon",
        then = "apply_search_results"
    )]
    pub fn refresh_summon(&mut self) -> crate::runtime_bridge::SearchFuture { self.do_refresh_summon() }
    #[draki(then = "apply_search_results")]
    pub fn set_query(&mut self, next: String) -> crate::runtime_bridge::SearchFuture { self.do_set_query(next) }
    #[draki(then = "apply_search_results")]
    pub fn set_query_input(&mut self, visible: String) -> crate::runtime_bridge::SearchFuture { self.do_set_query_input(visible) }
    #[draki(then = "apply_search_results")]
    pub fn exit_trigger(&mut self) -> crate::runtime_bridge::SearchFuture { self.do_exit_trigger() }
    #[draki(then = "apply_preview")]
    pub fn apply_search_results(&mut self, snapshot: rb::SearchSnapshot) -> rb::PreviewFuture { self.do_apply_search_results(snapshot) }
    pub fn apply_preview(&mut self, snapshot: crate::runtime_bridge::PreviewSnapshot) { self.do_apply_preview(snapshot) }
    #[draki(then = "apply_preview")]
    pub fn step_preview_page(&mut self, delta: i32) -> rb::PreviewFuture { self.do_step_preview_page(delta) }
    pub fn quick_look_selected(&mut self) { self.do_quick_look_selected() }
    #[draki(then = "apply_preview")]
    pub fn move_down(&mut self) -> crate::runtime_bridge::PreviewFuture { self.do_move_down() }
    #[draki(then = "apply_preview")]
    pub fn move_up(&mut self) -> crate::runtime_bridge::PreviewFuture { self.do_move_up() }
    #[draki(then = "apply_preview")]
    pub fn select_index(&mut self, idx: usize) -> crate::runtime_bridge::PreviewFuture { self.do_select_index(idx) }
    #[draki(then = "apply_preview")]
    pub fn preview_selected(&mut self) -> crate::runtime_bridge::PreviewFuture { self.do_preview_selected() }
    #[draki(then = "apply_search_results")]
    pub fn open_preview_dir(&mut self, path: String) -> rb::SearchFuture { self.do_open_preview_dir(path) }
    #[draki(then = "apply_search_results")]
    pub fn jump_preview_entry(&mut self, index: usize) -> rb::SearchFuture { self.do_jump_preview_entry(index) }
    #[draki(then = "apply_preview")]
    pub fn preview_specific_file(&mut self, path: String) -> rb::PreviewFuture { self.do_preview_specific_file(path) }
    #[draki(then = "apply_search_results")]
    pub fn open_breadcrumb_path(&mut self, path: String) -> crate::runtime_bridge::SearchFuture { self.do_open_breadcrumb_path(path) }
    #[draki(then = "apply_action_feedback")]
    pub fn activate_selected(&mut self) -> crate::runtime_bridge::ActionFuture { self.do_activate_selected() }
    pub fn apply_action_feedback(&mut self, feedback: crate::runtime_bridge::ActionFeedback) { self.do_apply_action_feedback(feedback) }
    pub fn set_snip_0(&mut self, value: String) { self.do_set_snip_0(value) }
    pub fn set_snip_1(&mut self, value: String) { self.do_set_snip_1(value) }
    pub fn set_snip_2(&mut self, value: String) { self.do_set_snip_2(value) }
    pub fn set_snip_3(&mut self, value: String) { self.do_set_snip_3(value) }
    pub fn set_snip_4(&mut self, value: String) { self.do_set_snip_4(value) }
    pub fn set_snip_5(&mut self, value: String) { self.do_set_snip_5(value) }
    pub fn submit_snippet_fill(&mut self) { self.do_submit_snippet_fill() }
    #[draki(then = "apply_search_results")]
    pub fn drill_into_selected(&mut self) -> crate::runtime_bridge::SearchFuture { self.do_drill_into_selected() }
    #[draki(then = "apply_search_results")]
    pub fn step_back(&mut self) -> crate::runtime_bridge::SearchFuture { self.do_step_back() }
    pub fn reveal_selected_in_finder(&mut self) { self.do_reveal_selected_in_finder() }
    pub fn toggle_buffer_selected(&mut self) { self.do_toggle_buffer_selected() }
    pub fn copy_selected_path(&mut self) { self.do_copy_selected_path() }
    #[draki(then = "apply_search_results")]
    pub fn handle_escape(&mut self) -> rb::SearchFuture { self.do_handle_escape() }
    pub fn enter_insert(&mut self) { self.do_enter_insert() }
    pub fn toggle_cheatsheet(&mut self) { self.do_toggle_cheatsheet() }
    pub fn toggle_vim_mode(&mut self) { self.do_toggle_vim_mode() }
    #[draki(then = "apply_preview")]
    pub fn jump_visible_digit(&mut self, digit: usize) -> crate::runtime_bridge::PreviewFuture { self.do_jump_visible_digit(digit) }
    #[draki(then = "apply_preview")]
    pub fn jump_first(&mut self) -> crate::runtime_bridge::PreviewFuture { self.do_jump_first() }
    #[draki(then = "apply_preview")]
    pub fn jump_last(&mut self) -> crate::runtime_bridge::PreviewFuture { self.do_jump_last() }
    #[draki(then = "apply_search_results")]
    pub fn jump_history(&mut self, delta: i32) -> rb::SearchFuture { self.do_jump_history(delta) }
    #[draki(then = "apply_leap")]
    pub fn activate_leap_action(&mut self, slot: usize) -> crate::runtime_bridge::LeapFuture { self.do_activate_leap_action(slot) }
    #[draki(then = "apply_action_feedback")]
    pub fn activate_secondary(&mut self, slot: usize) -> crate::runtime_bridge::ActionFuture { self.do_activate_secondary(slot) }
    #[draki(then = "apply_action_feedback")]
    pub fn activate_control(&mut self, item_id: String, value: String) -> rb::ActionFuture { self.do_activate_control(item_id, value) }
    #[draki(then = "apply_leap")]
    pub fn vim_space(&mut self) -> crate::runtime_bridge::LeapFuture { self.do_vim_space() }
    #[draki(then = "apply_preview")]
    pub fn apply_leap(&mut self, outcome: rb::LeapOutcome) -> rb::PreviewFuture { self.do_apply_leap(outcome) }
    #[draki(then = "apply_leap")]
    pub fn expand_preview_or_drill(&mut self) -> crate::runtime_bridge::LeapFuture { self.do_expand_preview_or_drill() }
    #[draki(then = "apply_search_results")]
    pub fn collapse_preview_or_parent(&mut self) -> crate::runtime_bridge::SearchFuture { self.do_collapse_preview_or_parent() }
    #[draki(then = "apply_preview")]
    pub fn toggle_preview_pane(&mut self) -> crate::runtime_bridge::PreviewFuture { self.do_toggle_preview_pane() }
    pub fn yank_selected(&mut self) { self.do_yank_selected() }
    #[draki(then = "apply_preview")]
    pub fn page_move(&mut self, delta: i32) -> rb::PreviewFuture { self.do_page_move(delta) }
    pub fn scroll_preview(&mut self, delta: i32) { self.do_scroll_preview(delta) }
    #[draki(then = "apply_search_results")]
    pub fn cycle_mode(&mut self, delta: i32) -> rb::SearchFuture { self.do_cycle_mode(delta) }
    #[draki(then = "apply_search_results")]
    pub fn select_mode(&mut self, id: String) -> rb::SearchFuture { self.do_select_mode(id) }
    #[draki(then = "apply_search_results")]
    pub fn toggle_query_flag(&mut self, slot: usize) -> rb::SearchFuture { self.do_toggle_query_flag(slot) }
    #[draki(then = "apply_search_results")]
    pub fn clear_context_path(&mut self) -> rb::SearchFuture { self.do_clear_context_path() }
    pub fn open_action_drawer(&mut self) { self.do_open_action_drawer() }
    pub fn close_action_drawer(&mut self) { self.do_close_action_drawer() }
    pub fn set_action_drawer_query(&mut self, next: String) { self.do_set_action_drawer_query(next) }
    pub fn move_drawer(&mut self, delta: i32) { self.do_move_drawer(delta) }
    #[draki(then = "apply_leap")]
    pub fn activate_drawer(&mut self) -> rb::LeapFuture { self.do_activate_drawer() }
    #[draki(then = "apply_leap")]
    pub fn activate_drawer_index(&mut self, index: usize) -> rb::LeapFuture { self.do_activate_drawer_index(index) }
    #[draki(then = "apply_search_results")]
    pub fn clear_trigger(&mut self) -> crate::runtime_bridge::SearchFuture { self.do_clear_trigger() }
    pub fn open_settings(&mut self) { self.do_open_settings() }
    #[draki(
        on_plugin_event = "spark-host:config-changed",
        then = "apply_search_results"
    )]
    pub fn reload_host_config(&mut self) -> crate::runtime_bridge::SearchFuture { self.do_reload_host_config() }
    #[draki(on_plugin_event = "spark-host:locale-changed")]
    pub fn apply_locale(&mut self, payload: String) { self.do_apply_locale(payload) }
    pub fn open_keyboard_settings(&mut self) { self.do_open_keyboard_settings() }
    pub fn disable_spotlight_and_bind_cmd_space(&mut self) { self.do_disable_spotlight_and_bind_cmd_space() }
    pub fn restore_spotlight_hotkey(&mut self) { self.do_restore_spotlight_hotkey() }
    pub fn choose_custom_hotkey(&mut self, shortcut: String) { self.do_choose_custom_hotkey(shortcut) }
    pub fn dismiss_onboarding(&mut self) { self.do_dismiss_onboarding() }
}
