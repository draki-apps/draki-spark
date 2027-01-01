use std::collections::HashMap;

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
    pub(crate) fn do_set_snip_0(&mut self, value: String) {
        self.set_snippet_value(0, value);
    }
    pub(crate) fn do_set_snip_1(&mut self, value: String) {
        self.set_snippet_value(1, value);
    }
    pub(crate) fn do_set_snip_2(&mut self, value: String) {
        self.set_snippet_value(2, value);
    }
    pub(crate) fn do_set_snip_3(&mut self, value: String) {
        self.set_snippet_value(3, value);
    }
    pub(crate) fn do_set_snip_4(&mut self, value: String) {
        self.set_snippet_value(4, value);
    }
    pub(crate) fn do_set_snip_5(&mut self, value: String) {
        self.set_snippet_value(5, value);
    }
    pub(crate) fn do_submit_snippet_fill(&mut self) {
        if !self.show_snippet_fill {
            return;
        }
        self.refresh_snippet_fill_preview();
        let text = self.snippet_fill_preview.clone();
        let name = self.snippet_fill_name.clone();
        match crate::runtime_bridge::copy_text(&text) {
            Ok(()) => {
                self.status_toast = format!("Copied snippet: {name}");
                self.close_snippet_fill();
                crate::runtime_bridge::hide_launcher();
            }
            Err(err) => self.status_toast = format!("Copy failed: {err}"),
        }
    }
    pub(crate) fn open_snippet_fill(&mut self, feedback: &crate::runtime_bridge::ActionFeedback) {
        self.clear_snippet_slots();
        self.show_snippet_fill = true;
        self.snippet_fill_name = feedback.snippet_fill_name.clone();
        self.internal.snippet_fill_body = feedback.snippet_fill_body.clone();
        self.internal.snippet_fill_clipboard = feedback.snippet_fill_clipboard.clone();
        let mut count = 0;
        for field in feedback.snippet_fill_fields.iter().take(6) {
            self.assign_snippet_slot(count, field.index, field.label.clone(), field.value.clone());
            count += 1;
        }
        self.snippet_fill_count = count;
        self.refresh_snippet_fill_preview();
    }
    pub(crate) fn set_snippet_value(&mut self, slot: usize, value: String) {
        if slot >= self.snippet_fill_count {
            return;
        }
        match slot {
            0 => self.snip_value_0 = value,
            1 => self.snip_value_1 = value,
            2 => self.snip_value_2 = value,
            3 => self.snip_value_3 = value,
            4 => self.snip_value_4 = value,
            5 => self.snip_value_5 = value,
            _ => return,
        }
        self.refresh_snippet_fill_preview();
    }
    pub(crate) fn assign_snippet_slot(
        &mut self,
        slot: usize,
        index: u32,
        label: String,
        value: String,
    ) {
        match slot {
            0 => {
                self.internal.snip_index_0 = index;
                self.snip_label_0 = label;
                self.snip_value_0 = value;
            }
            1 => {
                self.internal.snip_index_1 = index;
                self.snip_label_1 = label;
                self.snip_value_1 = value;
            }
            2 => {
                self.internal.snip_index_2 = index;
                self.snip_label_2 = label;
                self.snip_value_2 = value;
            }
            3 => {
                self.internal.snip_index_3 = index;
                self.snip_label_3 = label;
                self.snip_value_3 = value;
            }
            4 => {
                self.internal.snip_index_4 = index;
                self.snip_label_4 = label;
                self.snip_value_4 = value;
            }
            5 => {
                self.internal.snip_index_5 = index;
                self.snip_label_5 = label;
                self.snip_value_5 = value;
            }
            _ => {}
        }
    }
    pub(crate) fn clear_snippet_slots(&mut self) {
        self.assign_snippet_slot(0, 0, String::new(), String::new());
        self.assign_snippet_slot(1, 0, String::new(), String::new());
        self.assign_snippet_slot(2, 0, String::new(), String::new());
        self.assign_snippet_slot(3, 0, String::new(), String::new());
        self.assign_snippet_slot(4, 0, String::new(), String::new());
        self.assign_snippet_slot(5, 0, String::new(), String::new());
    }
    pub(crate) fn close_snippet_fill(&mut self) {
        self.show_snippet_fill = false;
        self.snippet_fill_name.clear();
        self.internal.snippet_fill_body.clear();
        self.internal.snippet_fill_clipboard.clear();
        self.snippet_fill_preview.clear();
        self.snippet_fill_count = 0;
        self.clear_snippet_slots();
    }
    pub(crate) fn snippet_slot(&self, slot: usize) -> Option<(u32, String)> {
        if slot >= self.snippet_fill_count {
            return None;
        }
        match slot {
            0 => Some((self.internal.snip_index_0, self.snip_value_0.clone())),
            1 => Some((self.internal.snip_index_1, self.snip_value_1.clone())),
            2 => Some((self.internal.snip_index_2, self.snip_value_2.clone())),
            3 => Some((self.internal.snip_index_3, self.snip_value_3.clone())),
            4 => Some((self.internal.snip_index_4, self.snip_value_4.clone())),
            5 => Some((self.internal.snip_index_5, self.snip_value_5.clone())),
            _ => None,
        }
    }
    pub(crate) fn refresh_snippet_fill_preview(&mut self) {
        let mut values = HashMap::new();
        for slot in 0..self.snippet_fill_count.min(6) {
            if let Some((index, value)) = self.snippet_slot(slot) {
                values.insert(index, value);
            }
        }
        let clipboard = self.internal.snippet_fill_clipboard.clone();
        let clip = if clipboard.is_empty() {
            None
        } else {
            Some(clipboard.as_str())
        };
        self.snippet_fill_preview = spark_plugins_builtin::render_snippet_with_values(
            &self.internal.snippet_fill_body,
            &values,
            clip,
        );
    }
}
