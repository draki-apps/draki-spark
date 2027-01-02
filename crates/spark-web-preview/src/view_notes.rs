use super::{NoteBlockDisplay, NoteCardDisplay, NoteTagChipDisplay, State};
use crate::engine::{QuickNote, parse_note_markdown, truncate_chars};

fn to_block_displays(note_id: &str, body: &str) -> (Vec<NoteBlockDisplay>, usize, usize, usize) {
    let (blocks, stats) = parse_note_markdown(body);
    let out = blocks
        .into_iter()
        .map(|b| NoteBlockDisplay {
            key: format!("{note_id}:{}", b.key),
            is_task: b.is_task,
            checked: b.checked,
            indent_level: b.indent_level,
            toggle_payload: format!("{note_id}|{}", b.line_index),
            text: b.text,
            markdown: b.markdown,
        })
        .collect();
    (out, stats.done_tasks, stats.total_tasks, stats.word_count)
}

fn to_card_display(note: &QuickNote, active_id: &str) -> NoteCardDisplay {
    let (_, stats) = parse_note_markdown(&note.body);
    let tasks_badge = if stats.total_tasks > 0 {
        format!("{}/{}", stats.done_tasks, stats.total_tasks)
    } else {
        String::new()
    };
    NoteCardDisplay {
        id: note.id.clone(),
        slug: note.slug.clone(),
        title: note.title.clone(),
        snippet: stats.snippet,
        primary_tag: note.tags.first().cloned().unwrap_or_default(),
        updated_label: note.updated_label.clone(),
        pinned: note.pinned,
        tasks_badge,
        is_active: note.id == active_id,
    }
}

impl State {
    pub(super) fn sync_preview_note(&mut self, active_note_id: Option<&str>) {
        let Some(note_id) = active_note_id else {
            self.preview_note_id.clear();
            self.preview_note_pinned = false;
            self.preview_note_tasks_label.clear();
            self.preview_note_blocks.clear();
            return;
        };
        let Some(note) = self.engine.notes.iter().find(|n| n.id == note_id) else {
            self.preview_note_id.clear();
            self.preview_note_blocks.clear();
            return;
        };
        let (blocks, done, total, _) = to_block_displays(&note.id, &note.body);
        self.preview_note_id = note.id.clone();
        self.preview_note_pinned = note.pinned;
        self.preview_note_tasks_label = if total > 0 {
            format!("{done}/{total} tasks")
        } else {
            "Markdown".to_string()
        };
        self.preview_note_blocks = blocks;
    }

    pub(super) fn sync_notes_drawer(&mut self) {
        self.webdav_status = self.engine.webdav_status.clone();
        self.webdav_label = if self.webdav_status == "synced" {
            format!(
                "WebDAV Synced · HTTPS Keychain · ETag v{}",
                self.engine.webdav_etag_rev
            )
        } else {
            format!(
                "Queued 15s auto-push · ETag v{}*",
                self.engine.webdav_etag_rev
            )
        };

        self.note_tag_chips = self
            .engine
            .note_tag_stats()
            .into_iter()
            .map(|s| NoteTagChipDisplay {
                active: self.notes_active_tag == s.tag,
                tag: s.tag,
                count_label: s.count.to_string(),
            })
            .collect();

        let filter_lower = self.notes_filter_query.trim().to_lowercase();
        let active_tag = self.notes_active_tag.clone();
        let matching: Vec<&QuickNote> = self
            .engine
            .notes
            .iter()
            .filter(|n| {
                (active_tag.is_empty() || n.tags.iter().any(|t| t.eq_ignore_ascii_case(&active_tag)))
                    && (filter_lower.is_empty()
                        || n.title.to_lowercase().contains(&filter_lower)
                        || n.body.to_lowercase().contains(&filter_lower)
                        || n.tags
                            .iter()
                            .any(|t| t.to_lowercase().contains(&filter_lower)))
            })
            .collect();

        if !matching.is_empty() && !matching.iter().any(|n| n.id == self.active_note_id) {
            self.active_note_id = matching[0].id.clone();
        } else if self.active_note_id.is_empty()
            && let Some(first) = self.engine.notes.first()
        {
            self.active_note_id = first.id.clone();
        }

        self.pinned_notes = matching
            .iter()
            .filter(|n| n.pinned)
            .map(|n| to_card_display(n, &self.active_note_id))
            .collect();
        self.recent_notes = matching
            .iter()
            .filter(|n| !n.pinned)
            .map(|n| to_card_display(n, &self.active_note_id))
            .collect();
        self.notes_total_label = format!("{} notes", self.engine.notes.len());

        if let Some(active) = self
            .engine
            .notes
            .iter()
            .find(|n| n.id == self.active_note_id)
        {
            let (blocks, done, total, words) = to_block_displays(&active.id, &active.body);
            self.active_note_slug = format!("{}.md", active.slug);
            self.active_note_title = active.title.clone();
            self.active_note_tags_label = active.tags.join(" ");
            self.active_note_updated = active.updated_label.clone();
            self.active_note_pinned = active.pinned;
            self.active_note_raw = active.body.clone();
            self.active_note_blocks = blocks;
            self.active_note_words_label = format!("{words} words");
            self.active_note_tasks_label = if total > 0 {
                format!("{done}/{total} tasks")
            } else {
                "0 tasks".to_string()
            };
        }
    }

    pub(super) fn do_toggle_notes_drawer(&mut self) {
        self.show_notes_drawer = !self.show_notes_drawer;
        if self.show_notes_drawer {
            self.show_settings = false;
            self.show_history_search = false;
            self.vim_normal = false;
            if !self.preview_note_id.is_empty() {
                self.active_note_id = self.preview_note_id.clone();
            }
            self.sync_notes_drawer();
            self.toast =
                "Quick Notes Scratchpad · Click checkboxes, filter #tags, or Sync WebDAV"
                    .to_string();
        }
    }

    pub(super) fn do_open_notes_for_active(&mut self) {
        if !self.preview_note_id.is_empty() {
            self.active_note_id = self.preview_note_id.clone();
        }
        self.show_settings = false;
        self.show_history_search = false;
        self.show_notes_drawer = true;
        self.vim_normal = false;
        self.sync_notes_drawer();
    }

    pub(super) fn do_select_note(&mut self, note_id: String) {
        self.active_note_id = note_id;
        self.sync_notes_drawer();
    }

    pub(super) fn do_set_notes_filter(&mut self, query: String) {
        self.notes_filter_query = query;
        self.sync_notes_drawer();
    }

    pub(super) fn do_toggle_notes_tag(&mut self, tag: String) {
        if self.notes_active_tag == tag {
            self.notes_active_tag.clear();
        } else {
            self.notes_active_tag = tag;
        }
        self.sync_notes_drawer();
    }

    pub(super) fn do_apply_launcher_note_tag(&mut self, tag: String) {
        self.reset_history_nav();
        self.query = if tag.is_empty() {
            "note ".to_string()
        } else {
            format!("note {tag}")
        };
        self.selected_idx = 0;
        self.refresh();
    }

    pub(super) fn do_clear_notes_filters(&mut self) {
        self.notes_filter_query.clear();
        self.notes_active_tag.clear();
        self.sync_notes_drawer();
    }

    pub(super) fn do_toggle_pin_note(&mut self, note_id: String) {
        let target = if note_id.is_empty() {
            self.active_note_id.clone()
        } else {
            note_id
        };
        if let Some((title, pinned)) = self.engine.toggle_note_pin(&target) {
            self.toast = format!(
                "{} `{title}`",
                if pinned { "Pinned" } else { "Unpinned" }
            );
            self.refresh();
        }
    }

    pub(super) fn do_toggle_note_task(&mut self, encoded: String) {
        let Some((note_id, line_str)) = encoded.split_once('|') else {
            return;
        };
        let Ok(line_idx) = line_str.parse::<usize>() else {
            return;
        };
        if let Some(msg) = self.engine.toggle_note_checkbox(note_id, line_idx) {
            self.toast = msg;
            self.refresh();
        }
    }

    pub(super) fn do_submit_notes_quick_task(&mut self) {
        let text = self.notes_quick_input.trim().to_string();
        if text.is_empty() {
            return;
        }
        let target = self.active_note_id.clone();
        if let Some(msg) = self.engine.append_note_task(&target, &text) {
            self.notes_quick_input.clear();
            self.toast = msg;
            self.refresh();
        }
    }

    pub(super) fn do_create_demo_note(&mut self) {
        let seed = if self.notes_quick_input.trim().is_empty() {
            let tag = if self.notes_active_tag.is_empty() {
                "#scratchpad"
            } else {
                self.notes_active_tag.as_str()
            };
            format!("Scratchpad Memo #{} {tag}", self.engine.notes.len() + 1)
        } else {
            std::mem::take(&mut self.notes_quick_input)
        };
        self.toast = self.engine.execute_custom("create_note", &seed);
        if let Some(first) = self.engine.notes.first() {
            self.active_note_id = first.id.clone();
        }
        self.refresh();
    }

    pub(super) fn do_copy_active_note(&mut self) {
        if !self.active_note_raw.is_empty() {
            self.toast = format!("Copied: {}", truncate_chars(&self.active_note_raw, 48));
        }
    }

    pub(super) fn do_sync_webdav_now(&mut self) {
        self.toast = self.engine.sync_notes_webdav();
        self.refresh();
    }
}
