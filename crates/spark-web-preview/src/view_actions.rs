use super::{ModePillDisplay, State};
use crate::engine::truncate_chars;

impl State {
    pub(super) fn do_set_query(&mut self, value: String) {
        if self.vim_normal {
            return;
        }
        self.reset_history_nav();
        self.query = value;
        self.selected_idx = 0;
        self.refresh();
    }

    pub(super) fn do_clear_query(&mut self) {
        self.reset_history_nav();
        self.query.clear();
        self.selected_idx = 0;
        self.vim_normal = false;
        self.refresh();
    }

    pub(super) fn do_run_preset(&mut self, preset: String) {
        self.show_settings = false;
        self.show_notes_drawer = false;
        self.show_history_search = false;
        self.vim_normal = false;
        self.reset_history_nav();
        self.query = preset;
        self.selected_idx = 0;
        self.refresh();
    }

    pub(super) fn do_set_context(&mut self, app: String) {
        let normalized = match app.as_str() {
            "browser" | "terminal" | "editor" => app.as_str(),
            _ => "finder",
        };
        self.show_settings = false;
        self.show_notes_drawer = false;
        self.show_history_search = false;
        self.vim_normal = false;
        self.reset_history_nav();
        self.context_app = normalized.to_string();
        self.query.clear();
        self.selected_idx = 0;
        let label = match normalized {
            "browser" => "Browser (Active Tab: github.com/draki-apps/spark)",
            "terminal" => "Terminal (cwd: ~/projects/spark)",
            "editor" => "VS Code (Workspace: draki-spark)",
            _ => "Finder (Selected: ~/projects/spark/Cargo.toml)",
        };
        self.toast = format!("Context -> {label}");
        self.refresh();
    }

    pub(super) fn do_reset_preview(&mut self) {
        *self = Self::new_default();
    }

    pub(super) fn do_select_mode(&mut self, mode_id: String) {
        if let Some(pill) = self.mode_pills.iter().find(|p| p.id == mode_id).cloned() {
            self.apply_mode_pill(&pill);
        }
    }

    pub(super) fn apply_mode_pill(&mut self, pill: &ModePillDisplay) {
        self.show_settings = false;
        self.show_notes_drawer = false;
        self.show_history_search = false;
        self.vim_normal = false;
        self.reset_history_nav();
        self.query = pill.target_query.clone();
        self.selected_idx = 0;
        self.toast = format!("Context Tool -> {}", pill.label);
        self.refresh();
    }

    pub(super) fn step_mode(&mut self, delta: isize) {
        let len = self.mode_pills.len();
        if len <= 1 {
            return;
        }
        let cur = self.mode_pills.iter().position(|p| p.active).unwrap_or(0) as isize;
        let next = (cur + delta).rem_euclid(len as isize) as usize;
        if let Some(pill) = self.mode_pills.get(next).cloned() {
            self.apply_mode_pill(&pill);
        }
    }

    pub(super) fn do_select_by_id(&mut self, id: String) {
        if let Some(pos) = self.raw_items.iter().position(|item| item.id == id) {
            if self.selected_idx == pos {
                self.activate_item(pos);
            } else {
                self.selected_idx = pos;
                self.sync_view_rows();
            }
        }
    }

    pub(super) fn do_move_down(&mut self) {
        if !self.raw_items.is_empty() && self.selected_idx + 1 < self.raw_items.len() {
            self.selected_idx += 1;
            self.sync_view_rows();
        }
    }

    pub(super) fn do_move_up(&mut self) {
        if self.selected_idx > 0 {
            self.selected_idx -= 1;
            self.sync_view_rows();
        }
    }

    pub(super) fn do_open_breadcrumb(&mut self, target_query: String) {
        self.reset_history_nav();
        self.query = target_query;
        self.selected_idx = 0;
        self.vim_normal = false;
        self.refresh();
    }

    pub(super) fn do_run_footer_slot(&mut self, slot: String) {
        let idx = slot.parse::<usize>().unwrap_or(0);
        let Some(chip) = self.footer_chips.get(idx).cloned() else {
            return;
        };
        match chip.action.as_str() {
            "preset" | "complete" => {
                self.reset_history_nav();
                self.query = chip.payload;
                self.selected_idx = 0;
                self.vim_normal = false;
                self.refresh();
            }
            "copy" => {
                self.toast = format!("Copied: {}", truncate_chars(&chip.payload, 48));
            }
            "pin_note" => {
                self.do_toggle_pin_note(chip.payload);
            }
            "open_notes" => {
                if !chip.payload.is_empty() {
                    self.active_note_id = chip.payload;
                }
                self.show_settings = false;
                self.show_history_search = false;
                self.show_notes_drawer = true;
                self.vim_normal = false;
                self.sync_notes_drawer();
            }
            "sync_webdav" => {
                self.do_sync_webdav_now();
            }
            _ => {
                self.toast = chip.payload;
            }
        }
    }

    pub(super) fn do_toggle_control(&mut self, control_key: String) {
        self.toast = self.engine.apply_control(&control_key, None);
        self.dark_mode = self.engine.controls.dark_mode;
        self.vim_mode = self.engine.controls.vim_mode;
        self.refresh();
    }

    pub(super) fn do_choose_control(&mut self, encoded: String) {
        if let Some((key, val)) = encoded.split_once('|') {
            self.toast = self.engine.apply_control(key, Some(val));
            self.dark_mode = self.engine.controls.dark_mode;
            self.vim_mode = self.engine.controls.vim_mode;
            self.refresh();
        }
    }

    pub(super) fn do_toggle_theme(&mut self) {
        self.dark_mode = !self.dark_mode;
        self.engine.controls.dark_mode = self.dark_mode;
        self.toast = if self.dark_mode {
            "Switched live GPUI canvas to Dark Mode".to_string()
        } else {
            "Switched live GPUI canvas to Light Mode".to_string()
        };
        self.refresh();
    }

    pub(super) fn do_toggle_settings(&mut self) {
        self.show_settings = !self.show_settings;
        if self.show_settings {
            self.show_notes_drawer = false;
            self.show_history_search = false;
            self.vim_normal = false;
        }
    }

    pub(super) fn do_toggle_plugin(&mut self, plugin_id: String) {
        let enabled = self.engine.toggle_plugin(&plugin_id);
        self.toast = format!(
            "Plugin `{plugin_id}` {}",
            if enabled { "enabled" } else { "disabled" }
        );
        self.refresh();
    }

    pub(super) fn do_toggle_vim_mode(&mut self) {
        self.vim_mode = !self.vim_mode;
        self.engine.controls.vim_mode = self.vim_mode;
        if !self.vim_mode {
            self.vim_normal = false;
        }
        self.toast = format!(
            "Vim / Leap Mode {}",
            if self.vim_mode { "ON" } else { "OFF" }
        );
        self.refresh();
    }

    pub(super) fn do_enter_normal(&mut self) {
        if self.show_history_search {
            self.do_close_history_restore();
            return;
        }
        if self.show_notes_drawer {
            self.show_notes_drawer = false;
            return;
        }
        if self.show_settings {
            self.show_settings = false;
            return;
        }
        if self.vim_mode && !self.vim_normal {
            self.vim_normal = true;
            self.toast =
                "Vim NORMAL · Press 1-9 to leap, A-G for footer actions, i to type".to_string();
        } else if self.vim_normal {
            self.vim_normal = false;
            self.reset_history_nav();
            self.query.clear();
            self.selected_idx = 0;
            self.refresh();
        }
    }

    pub(super) fn do_enter_insert(&mut self) {
        self.vim_normal = false;
        self.toast = "Vim INSERT · Typing enabled".to_string();
    }

    pub(super) fn do_leap_row(&mut self, num: String) {
        if !self.vim_normal {
            return;
        }
        if let Ok(n) = num.parse::<usize>()
            && n >= 1
            && n <= self.raw_items.len()
        {
            self.selected_idx = n - 1;
            self.sync_view_rows();
        }
    }

    pub(super) fn do_vim_footer_letter(&mut self, slot: String) {
        if !self.vim_normal {
            return;
        }
        self.do_run_footer_slot(slot);
    }

    pub(super) fn do_vim_space(&mut self) {
        if !self.vim_normal {
            return;
        }
        if let Some(item) = self.raw_items.get(self.selected_idx).cloned()
            && !item.control_kind.is_empty()
        {
            self.do_toggle_control(item.control_key);
        }
    }
}
