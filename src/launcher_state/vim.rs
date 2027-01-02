#[allow(unused_imports)]
use super::super::{
    ControlChoiceDisplay, DisplayItem, PathBreadcrumbDisplay, PreviewDirEntryDisplay,
    SecondaryActionDisplay, State,
};
#[allow(unused_imports)]
use super::rows::*;
#[allow(unused_imports)]
use super::triggers::*;
#[allow(unused_imports)]
use super::types::*;

impl State {
    pub(crate) fn do_enter_insert(&mut self) {
        self.cancel_mark_mode();
        self.vim_normal = false;
        self.show_cheatsheet = false;
        self.refresh_ghost_suggestion();
    }
    pub(crate) fn do_toggle_cheatsheet(&mut self) {
        if !self.vim_mode {
            return;
        }
        if !self.vim_normal && !self.show_cheatsheet {
            return;
        }
        self.show_cheatsheet = !self.show_cheatsheet;
    }
    #[cfg(test)]
    pub(crate) fn toggle_vim_mode(&mut self) {
        self.vim_mode = !self.vim_mode;
        self.vim_normal = false;
        self.show_cheatsheet = false;
        if let Err(err) = crate::runtime_bridge::save_vim_mode(self.vim_mode) {
            self.status_toast = format!("Could not save Vim mode: {err}");
        }
    }
    #[cfg(test)]
    pub(crate) fn activate_leap_action(
        &mut self,
        slot: usize,
    ) -> crate::runtime_bridge::LeapFuture {
        crate::runtime_bridge::leap_action(self.activate_secondary(slot))
    }
    pub(crate) fn do_activate_secondary(
        &mut self,
        slot: usize,
    ) -> crate::runtime_bridge::ActionFuture {
        let Some(item) = self.items.get(self.selected_index) else {
            return crate::runtime_bridge::idle_action(String::new());
        };
        if self.selected_actions.get(slot).is_none() {
            return crate::runtime_bridge::idle_action(String::new());
        }
        let id = item.id.clone();
        self.record_current_query_history();
        crate::runtime_bridge::activate_secondary_async(id, slot)
    }
    pub(crate) fn do_activate_control(
        &mut self,
        item_id: String,
        value: String,
    ) -> crate::runtime_bridge::ActionFuture {
        self.record_current_query_history();
        self.status_toast = "Working…".to_string();
        crate::runtime_bridge::activate_control_async(item_id, value)
    }
    pub(crate) fn do_vim_space(&mut self) -> crate::runtime_bridge::LeapFuture {
        let Some(item) = self.items.get(self.selected_index).cloned() else {
            return crate::runtime_bridge::leap_preview(self.do_toggle_preview_pane());
        };
        if item.control_kind.is_empty() {
            return crate::runtime_bridge::leap_preview(self.do_toggle_preview_pane());
        }
        let value = if item.control_kind == "choices" {
            next_control_value(&item.control_options, &item.control_value)
        } else {
            String::new()
        };
        if item.control_kind == "choices" && value.is_empty() {
            return crate::runtime_bridge::leap_preview(self.do_toggle_preview_pane());
        }
        self.record_current_query_history();
        self.status_toast = "Working…".to_string();
        crate::runtime_bridge::leap_action(crate::runtime_bridge::activate_control_async(
            item.id, value,
        ))
    }
    pub(crate) fn do_apply_leap(
        &mut self,
        outcome: crate::runtime_bridge::LeapOutcome,
    ) -> crate::runtime_bridge::PreviewFuture {
        match outcome {
            crate::runtime_bridge::LeapOutcome::Idle => crate::runtime_bridge::stale_preview(),
            crate::runtime_bridge::LeapOutcome::Search(snapshot) => {
                self.apply_search_snapshot(snapshot);
                self.maybe_load_selected_preview(false)
            }
            crate::runtime_bridge::LeapOutcome::Preview(snapshot) => {
                self.apply_preview(snapshot);
                crate::runtime_bridge::stale_preview()
            }
            crate::runtime_bridge::LeapOutcome::Action(feedback) => {
                self.apply_action_feedback(feedback);
                self.maybe_load_selected_preview(false)
            }
        }
    }
    pub(crate) fn do_expand_preview_or_drill(&mut self) -> crate::runtime_bridge::LeapFuture {
        if self.can_preview_right {
            let future = self.preview_selected();
            return Box::pin(
                async move { crate::runtime_bridge::LeapOutcome::Preview(future.await) },
            );
        }
        if self.can_drill_right {
            let future = self.drill_into_selected();
            return Box::pin(
                async move { crate::runtime_bridge::LeapOutcome::Search(future.await) },
            );
        }
        crate::runtime_bridge::leap_idle()
    }
    #[cfg(test)]
    pub(crate) fn collapse_preview_or_parent(&mut self) -> crate::runtime_bridge::SearchFuture {
        self.step_back()
    }
    pub(crate) fn do_toggle_preview_pane(&mut self) -> crate::runtime_bridge::PreviewFuture {
        if self.preview_open {
            self.clear_preview();
            return crate::runtime_bridge::stale_preview();
        }
        self.preview_selected()
    }
    pub(crate) fn rebuild_leap_actions(&mut self) {
        self.internal.leap_actions = self
            .selected_actions
            .iter()
            .take(LEAP_LETTERS.len())
            .enumerate()
            .map(|(index, action)| LeapActionDisplay {
                letter: LEAP_LETTERS[index].to_string(),
                label: action.label.clone(),
                hint: alt_slot_hint(index + 1),
                test_id: format!("spark-secondary-{}", index + 1),
                action: "secondary".to_string(),
            })
            .collect();
    }
}

pub(crate) fn alt_slot_hint_for_os(os: &str, slot_one_based: usize) -> String {
    if os == "macos" {
        format!("⌥{slot_one_based}")
    } else {
        format!("Alt+{slot_one_based}")
    }
}

pub(crate) fn alt_slot_hint(slot_one_based: usize) -> String {
    alt_slot_hint_for_os(std::env::consts::OS, slot_one_based)
}

pub(crate) fn reveal_label_for_os(os: &str) -> &'static str {
    match os {
        "macos" => "Reveal in Finder",
        "windows" => "Reveal in File Explorer",
        _ => "Reveal in Files",
    }
}

pub(crate) fn revealed_toast_for_os(os: &str) -> &'static str {
    match os {
        "macos" => "Revealed in Finder",
        "windows" => "Revealed in File Explorer",
        _ => "Revealed in Files",
    }
}

pub(crate) fn normalize_action_label_for_os(os: &str, label: &str) -> String {
    if label == "Reveal in Finder" {
        reveal_label_for_os(os).to_string()
    } else {
        label.to_string()
    }
}

pub(crate) fn format_shortcut_for_os(os: &str, raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() || os == "macos" || !trimmed.contains(['⌘', '⌥', '⇧', '⌃']) {
        return trimmed.to_string();
    }
    let mut has_ctrl = false;
    let mut has_alt = false;
    let mut has_shift = false;
    let mut key = String::new();
    for ch in trimmed.chars() {
        match ch {
            '⌘' | '⌃' => has_ctrl = true,
            '⌥' => has_alt = true,
            '⇧' => has_shift = true,
            other => key.push(other),
        }
    }
    let mut parts: Vec<&str> = Vec::with_capacity(4);
    if has_ctrl {
        parts.push("Ctrl");
    }
    if has_alt {
        parts.push("Alt");
    }
    if has_shift {
        parts.push("Shift");
    }
    let key_trimmed = key.trim();
    if !key_trimmed.is_empty() {
        parts.push(key_trimmed);
    }
    parts.join("+")
}

pub(crate) fn format_secondary_tooltip_for_os(
    os: &str,
    label: &str,
    slot_one_based: usize,
    shortcut_hint: &str,
) -> String {
    let norm_label = normalize_action_label_for_os(os, label);
    let slot = alt_slot_hint_for_os(os, slot_one_based);
    let norm_shortcut = format_shortcut_for_os(os, shortcut_hint);
    if norm_shortcut.is_empty() {
        format!("{norm_label} · {slot}")
    } else {
        format!("{norm_label} · {slot} · {norm_shortcut}")
    }
}
