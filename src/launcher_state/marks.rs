//! Launcher state transitions for global single-letter marks (`m` + `a-z`, `'` + `a-z`).

use super::super::{DisplayItem, MarkChipDisplay, State};
use super::rows::map_items;
use super::types::MarksRestoreSnapshot;
use crate::runtime_bridge::{self as rb, MarkJumpResult, MarkSource};

/// Extracts `(label, kind, target, icon_key)` from a launcher [`DisplayItem`] when pinnable.
pub(crate) fn infer_mark_from_display_item(
    item: &DisplayItem,
) -> Option<(String, spark_core::MarkKind, String, String)> {
    rb::infer_mark_candidate(&MarkSource {
        id: &item.id,
        title: &item.title,
        subtitle: &item.subtitle,
        kind: &item.kind,
        icon_key: &item.icon_key,
        icon_category: &item.icon_category,
        path: &item.path,
        autocomplete: &item.autocomplete,
        primary_action: &item.primary_action,
    })
}

/// Returns the slot letter if `id` refers to a rendered mark row (`spark-marks:slot:<letter>`).
pub(crate) fn mark_slot_from_item_id(id: &str) -> Option<char> {
    let raw = id.strip_prefix("spark-marks:slot:")?;
    parse_single_slot(raw)
}

fn parse_single_slot(raw: &str) -> Option<char> {
    let mut chars = raw.trim().chars();
    let ch = chars.next()?;
    (chars.next().is_none() && spark_core::MarkStore::is_valid_slot(ch))
        .then(|| ch.to_ascii_lowercase())
}

fn mark_kind_slug(kind: spark_core::MarkKind) -> &'static str {
    match kind {
        spark_core::MarkKind::Dir => "dir",
        spark_core::MarkKind::File => "file",
        spark_core::MarkKind::App => "app",
        spark_core::MarkKind::Url => "url",
    }
}

impl State {
    pub(crate) fn refresh_mark_chips(&mut self) {
        self.mark_chips = rb::stacked_mark_chips(rb::MAX_STACKED_MARK_CHIPS)
            .into_iter()
            .map(|entry| MarkChipDisplay {
                slot: entry.slot.to_string(),
                label: rb::display_mark_label(&entry),
                kind: mark_kind_slug(entry.kind).to_string(),
                target: rb::display_mark_target(&entry),
                icon_key: entry.icon_key,
            })
            .collect();
    }

    pub(crate) fn selected_mark_candidate(
        &self,
    ) -> Option<(String, spark_core::MarkKind, String, String)> {
        let item = self.items.get(self.selected_index)?;
        infer_mark_from_display_item(item)
    }

    pub(crate) fn enter_mark_set_mode(&mut self) {
        let Some((label, _, _, _)) = self.selected_mark_candidate() else {
            self.mark_mode.clear();
            self.status_toast = "Select a file, folder, app, or URL to pin".to_string();
            return;
        };
        self.mark_mode = "set".to_string();
        self.status_toast = format!("Press a–z to pin {label} (Esc to cancel)");
    }

    pub(crate) fn enter_mark_jump_mode(&mut self) {
        if self.mark_mode != "jump" {
            self.internal.marks_restore = Some(MarksRestoreSnapshot {
                items: self.items.clone(),
                selected_index: self.selected_index,
                preview_open: self.preview_open,
                status_toast: self.status_toast.clone(),
            });
        }
        self.mark_mode = "jump".to_string();
        self.refresh_mark_chips();
        let count = rb::list_marks().len();
        self.items = map_items(rb::marks_snapshot_items(""));
        self.selected_index = 0;
        self.clear_preview();
        self.sync_selection();
        self.status_toast = if count == 0 {
            "No marks pinned yet · Esc to cancel".to_string()
        } else {
            format!("{count} marks · press a–z to jump, ⌫ to remove, Esc to cancel")
        };
    }

    pub(crate) fn cancel_mark_mode(&mut self) -> bool {
        if self.mark_mode.is_empty() {
            return false;
        }
        let was_jump = self.mark_mode == "jump";
        self.mark_mode.clear();
        if was_jump {
            self.restore_marks_snapshot();
        } else {
            self.status_toast.clear();
        }
        true
    }

    fn restore_marks_snapshot(&mut self) {
        let Some(saved) = self.internal.marks_restore.take() else {
            return;
        };
        self.items = saved.items;
        self.selected_index = saved.selected_index;
        self.preview_open = saved.preview_open;
        self.status_toast = saved.status_toast;
        self.sync_selection();
    }

    fn pin_selected_to_slot(&mut self, slot: char) {
        let Some((label, kind, target, icon_key)) = self.selected_mark_candidate() else {
            self.mark_mode.clear();
            self.status_toast = "Select a file, folder, app, or URL to pin".to_string();
            return;
        };
        self.mark_mode.clear();
        match rb::save_mark(slot, label, kind, target, icon_key) {
            Ok(saved) => {
                self.refresh_mark_chips();
                self.status_toast = format!(
                    "Pinned {} to '{}",
                    rb::display_mark_label(&saved),
                    saved.slot
                );
                self.rebuild_drawer();
            }
            Err(err) => {
                self.status_toast = format!("Could not pin mark: {err}");
            }
        }
    }

    pub(crate) fn do_mark_key(&mut self, key: String) -> rb::SearchFuture {
        let trimmed = key.trim();
        match self.mark_mode.as_str() {
            "" => {
                if trimmed.eq_ignore_ascii_case("m") {
                    self.enter_mark_set_mode();
                } else if trimmed == "'" {
                    self.enter_mark_jump_mode();
                }
                rb::stale_search()
            }
            "set" => {
                if trimmed.eq_ignore_ascii_case("escape") {
                    self.cancel_mark_mode();
                } else if let Some(slot) = parse_single_slot(trimmed) {
                    self.pin_selected_to_slot(slot);
                }
                rb::stale_search()
            }
            "jump" => {
                if trimmed.eq_ignore_ascii_case("escape") {
                    self.cancel_mark_mode();
                    return rb::stale_search();
                }
                if trimmed.eq_ignore_ascii_case("enter") {
                    let selected_slot = self
                        .items
                        .get(self.selected_index)
                        .and_then(|item| mark_slot_from_item_id(&item.id));
                    return match selected_slot {
                        Some(slot) => self.do_jump_mark_slot(slot.to_string()),
                        None => {
                            self.cancel_mark_mode();
                            self.status_toast = "No marks pinned yet".to_string();
                            rb::stale_search()
                        }
                    };
                }
                if trimmed.eq_ignore_ascii_case("backspace")
                    || trimmed.eq_ignore_ascii_case("delete")
                {
                    if let Some(slot) = self
                        .items
                        .get(self.selected_index)
                        .and_then(|item| mark_slot_from_item_id(&item.id))
                    {
                        self.do_delete_mark_slot(slot.to_string());
                    }
                    return rb::stale_search();
                }
                if let Some(slot) = parse_single_slot(trimmed) {
                    return self.do_jump_mark_slot(slot.to_string());
                }
                rb::stale_search()
            }
            _ => {
                self.mark_mode.clear();
                rb::stale_search()
            }
        }
    }

    pub(crate) fn do_jump_mark_slot(&mut self, slot: String) -> rb::SearchFuture {
        let Some(ch) = parse_single_slot(&slot) else {
            return rb::stale_search();
        };
        let was_jump = self.mark_mode == "jump";
        let Some(entry) = rb::get_mark(ch) else {
            if was_jump {
                self.cancel_mark_mode();
            } else {
                self.mark_mode.clear();
            }
            self.status_toast = format!("No mark set on '{ch}");
            return rb::stale_search();
        };
        self.mark_mode.clear();
        match rb::activate_mark(&entry) {
            MarkJumpResult::BrowseDir(browse_query) => {
                if was_jump {
                    self.restore_marks_snapshot();
                } else {
                    self.internal.marks_restore = None;
                }
                self.remember_current();
                self.preview_open = true;
                self.internal.keyword_expanded = false;
                self.commit_query(browse_query)
            }
            MarkJumpResult::Opened { toast } => {
                if was_jump {
                    self.restore_marks_snapshot();
                }
                self.status_toast = toast;
                rb::stale_search()
            }
            MarkJumpResult::Failed(err) => {
                if was_jump {
                    self.restore_marks_snapshot();
                }
                self.status_toast = err;
                rb::stale_search()
            }
        }
    }

    #[cfg(test)]
    pub(crate) fn delete_mark_slot(&mut self, slot: String) {
        self.do_delete_mark_slot(slot);
    }

    pub(crate) fn do_delete_mark_slot(&mut self, slot: String) {
        let Some(ch) = parse_single_slot(&slot) else {
            return;
        };
        match rb::remove_mark(ch) {
            Ok(true) => {
                self.refresh_mark_chips();
                if self.mark_mode == "jump" {
                    self.items = map_items(rb::marks_snapshot_items(""));
                    if !self.items.is_empty() && self.selected_index >= self.items.len() {
                        self.selected_index = self.items.len() - 1;
                    }
                    self.sync_selection();
                } else if self.trigger_kind == "marks" {
                    let filter = if self.internal.trigger_keyword == "'" {
                        self.query_input.trim_start_matches('\'').trim()
                    } else {
                        self.query_input.trim()
                    };
                    self.items = map_items(rb::marks_snapshot_items(filter));
                    if !self.items.is_empty() && self.selected_index >= self.items.len() {
                        self.selected_index = self.items.len() - 1;
                    }
                    self.sync_selection();
                }
                self.status_toast = format!("Removed mark '{ch}");
                self.rebuild_drawer();
            }
            Ok(false) => {
                self.status_toast = format!("No mark set on '{ch}");
            }
            Err(err) => {
                self.status_toast = format!("Could not remove mark: {err}");
            }
        }
    }
}
