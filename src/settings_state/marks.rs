use super::super::*;

pub(crate) fn map_marks(entries: Vec<spark_core::MarkEntry>) -> Vec<MarkDisplay> {
    entries
        .into_iter()
        .map(|entry| MarkDisplay {
            slot: entry.slot.to_string(),
            label: crate::runtime_bridge::display_mark_label(&entry),
            kind: crate::runtime_bridge::mark_kind_label(entry.kind).to_string(),
            target: crate::runtime_bridge::display_mark_target(&entry),
        })
        .collect()
}

impl State {
    pub(crate) fn reload_marks(&mut self) {
        self.marks = map_marks(crate::runtime_bridge::list_marks());
        self.mark_count = self.marks.len();
    }

    pub(crate) fn do_on_config_changed(&mut self) {
        self.reload_marks();
        self.query_history_enabled = crate::runtime_bridge::load_query_history_enabled();
        self.query_history_count = crate::runtime_bridge::query_history_count();
    }

    pub(crate) fn do_delete_mark(&mut self, slot: String) {
        let mut chars = slot.trim().chars();
        let Some(ch) = chars.next() else {
            return;
        };
        if chars.next().is_some() || !spark_core::MarkStore::is_valid_slot(ch) {
            return;
        }
        let lower = ch.to_ascii_lowercase();
        match crate::runtime_bridge::remove_mark(lower) {
            Ok(true) => {
                self.reload_marks();
                self.status_toast = format!("Removed mark '{lower}");
            }
            Ok(false) => {
                self.reload_marks();
                self.status_toast = format!("No mark set on '{lower}");
            }
            Err(err) => {
                self.status_toast = format!("Could not remove mark: {err}");
            }
        }
    }

    pub(crate) fn do_open_marks_file(&mut self) {
        match crate::runtime_bridge::open_marks_file() {
            Ok(()) => self.status_toast = "Opened marks.json".to_string(),
            Err(err) => self.status_toast = format!("Could not open marks.json: {err}"),
        }
    }
}
