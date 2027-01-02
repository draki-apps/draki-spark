#[allow(unused_imports)]
use super::super::{
    ControlChoiceDisplay, DisplayItem, DrawerActionDisplay, PathBreadcrumbDisplay,
    PreviewDirEntryDisplay, SecondaryActionDisplay, State,
};
#[allow(unused_imports)]
use super::marks::{infer_mark_from_display_item, mark_slot_from_item_id};
#[allow(unused_imports)]
use super::switch_plan::display_dir;
#[allow(unused_imports)]
use super::types::*;

impl State {
    #[cfg(test)]
    pub(crate) fn open_action_drawer(&mut self) {
        self.do_open_action_drawer();
    }

    pub(crate) fn do_drawer_mode(&mut self, mode: String) {
        match mode.as_str() {
            "open" => self.do_open_action_drawer(),
            "close" => self.do_close_action_drawer(),
            "toggle" => {
                if self.show_action_drawer {
                    self.do_close_action_drawer();
                } else {
                    self.do_open_action_drawer();
                }
            }
            "normal" if self.show_action_drawer && self.vim_mode => {
                self.action_drawer_normal = true;
            }
            "insert" if self.show_action_drawer => {
                self.action_drawer_normal = false;
            }
            "next" => self.do_move_drawer(1),
            "prev" => self.do_move_drawer(-1),
            "first" => self.do_move_drawer(-10_000),
            "last" => self.do_move_drawer(10_000),
            _ => {}
        }
    }

    pub(crate) fn do_open_action_drawer(&mut self) {
        self.close_history_overlay_discard();
        self.action_drawer_query.clear();
        self.action_drawer_index = 0;
        self.action_drawer_normal = self.vim_mode && self.vim_normal;
        self.show_action_drawer = true;
        self.rebuild_drawer();
        self.refresh_ghost_suggestion();
    }

    pub(crate) fn do_close_action_drawer(&mut self) {
        self.show_action_drawer = false;
        self.action_drawer_normal = false;
        self.action_drawer_query.clear();
        self.action_drawer_index = 0;
        self.refresh_ghost_suggestion();
    }

    pub(crate) fn do_set_action_drawer_query(&mut self, next: String) {
        self.action_drawer_query = next;
        self.action_drawer_index = 0;
        self.rebuild_drawer();
    }

    pub(crate) fn do_move_drawer(&mut self, delta: i32) {
        if !self.show_action_drawer || self.drawer_actions.is_empty() {
            return;
        }
        let len = self.drawer_actions.len() as i32;
        let next = (self.action_drawer_index as i32 + delta).clamp(0, len - 1);
        self.action_drawer_index = next as usize;
    }

    pub(crate) fn do_activate_drawer_index(
        &mut self,
        index: usize,
    ) -> crate::runtime_bridge::LeapFuture {
        let resolved = if index == usize::MAX {
            self.action_drawer_index
        } else {
            index
        };
        let Some(action) = self.drawer_actions.get(resolved).cloned() else {
            return crate::runtime_bridge::leap_idle();
        };
        self.show_action_drawer = false;
        self.action_drawer_normal = false;
        self.refresh_ghost_suggestion();
        if action.kind == "secondary" {
            let slot = action.entry_id.parse().unwrap_or(usize::MAX);
            return crate::runtime_bridge::leap_action(self.activate_secondary(slot));
        }
        if action.kind == "mark-pin" {
            self.enter_mark_set_mode();
            return crate::runtime_bridge::leap_idle();
        }
        if action.kind == "mark-remove" {
            self.do_delete_mark_slot(action.payload);
            return crate::runtime_bridge::leap_idle();
        }
        self.record_current_query_history();
        if action.action_id.is_empty() {
            let future = self.open_grep_at(&action.payload);
            return Box::pin(
                async move { crate::runtime_bridge::LeapOutcome::Search(future.await) },
            );
        }
        crate::runtime_bridge::leap_action(crate::runtime_bridge::execute_context_action_async(
            action.plugin_id,
            action.action_id,
            action.payload,
        ))
    }

    pub(crate) fn rebuild_drawer(&mut self) {
        if !self.show_action_drawer {
            return;
        }
        let query = self.action_drawer_query.trim().to_ascii_lowercase();
        let mut rows = self.drawer_rows();
        if !query.is_empty() {
            rows.retain(|row| row.label.to_ascii_lowercase().contains(&query));
        }
        for (index, row) in rows.iter_mut().enumerate() {
            row.hint = if index < 9 {
                (index + 1).to_string()
            } else {
                String::new()
            };
        }
        if rows.is_empty() {
            self.action_drawer_index = 0;
        } else if self.action_drawer_index >= rows.len() {
            self.action_drawer_index = rows.len() - 1;
        }
        self.drawer_actions = rows;
    }

    fn open_grep_at(&mut self, path: &str) -> crate::runtime_bridge::SearchFuture {
        if !path.trim().is_empty() {
            self.internal.ring_dir = display_dir(path);
        }
        self.commit_query("rg ".to_string())
    }

    fn drawer_rows(&self) -> Vec<DrawerActionDisplay> {
        let mut rows = Vec::new();
        for (index, action) in self.selected_actions.iter().enumerate() {
            rows.push(DrawerActionDisplay {
                label: action.label.clone(),
                hint: String::new(),
                kind: "secondary".to_string(),
                plugin_id: String::new(),
                action_id: action.id.clone(),
                payload: action.shortcut_hint.clone(),
                entry_id: index.to_string(),
            });
        }
        let Some(item) = self.items.get(self.selected_index) else {
            return rows;
        };
        let kind = if item.kind == "folder" {
            "directory"
        } else {
            item.kind.as_str()
        };
        let url = if matches!(kind, "url" | "browser-tab") {
            Some(item.path.as_str())
        } else {
            None
        };
        for spec in crate::runtime_bridge::context_actions_for_item(kind, &item.path, url) {
            rows.push(DrawerActionDisplay {
                label: spec.label,
                hint: String::new(),
                kind: "context".to_string(),
                plugin_id: spec.plugin_id,
                action_id: spec.action_id,
                payload: item.path.clone(),
                entry_id: spec.entry_id,
            });
        }
        if let Some((_, _, target, _)) = infer_mark_from_display_item(item) {
            rows.push(DrawerActionDisplay {
                label: "Pin to Mark (m + a-z)".to_string(),
                hint: String::new(),
                kind: "mark-pin".to_string(),
                plugin_id: String::new(),
                action_id: String::new(),
                payload: String::new(),
                entry_id: "mark-pin".to_string(),
            });
            if mark_slot_from_item_id(&item.id).is_none()
                && let Some(slot) = crate::runtime_bridge::find_mark_slot(&target)
            {
                rows.push(DrawerActionDisplay {
                    label: format!("Remove Mark '{slot}"),
                    hint: String::new(),
                    kind: "mark-remove".to_string(),
                    plugin_id: String::new(),
                    action_id: String::new(),
                    payload: slot.to_string(),
                    entry_id: format!("mark-remove-{slot}"),
                });
            }
        }
        rows
    }
}
