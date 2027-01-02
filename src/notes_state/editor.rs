use spark_core::notes::{
    compute_stats, extract_tags, extract_title_and_preview, toggle_checkbox_at_line,
};

use super::super::State;
use super::cache::patch_cached_summary;
use super::preview::{collect_tag_pills, parse_preview_blocks};
use crate::runtime_bridge as rb;

impl State {
    pub(crate) fn do_on_editor_change(&mut self, content: String) -> rb::NotesSaveFuture {
        if self.active_note_id.is_empty() {
            // Typing into an empty vault automatically initializes a fresh note so zero keystrokes are dropped.
            let Ok(doc) = rb::active_notes_store().create_note(None, &content) else {
                return Box::pin(async { rb::NotesSaveOutcome::stale(0) });
            };
            self.apply_loaded_document(&doc);
            self.refresh_sidebar_lists_only();
            self.apply_sync_snapshot(rb::notify_notes_mutated());
            let generation = self.next_save_generation();
            return Box::pin(async move { rb::NotesSaveOutcome::stale(generation) });
        }

        if content == self.editor_content {
            let generation = self.save_generation;
            return Box::pin(async move { rb::NotesSaveOutcome::stale(generation) });
        }

        let (derived_title, preview) = extract_title_and_preview(&self.active_note_id, &content);
        self.editor_title = derived_title.clone();
        self.editor_dirty = true;
        self.apply_live_markdown_metrics(content.clone(), &derived_title, &preview);
        self.schedule_debounced_save(content)
    }

    pub(crate) fn do_on_title_change(&mut self, title: String) -> rb::NotesSaveFuture {
        if self.active_note_id.is_empty() {
            let trimmed = title.trim();
            if trimmed.is_empty() {
                return Box::pin(async { rb::NotesSaveOutcome::stale(0) });
            }
            let Ok(doc) = rb::active_notes_store().create_note(Some(trimmed), "") else {
                return Box::pin(async { rb::NotesSaveOutcome::stale(0) });
            };
            self.apply_loaded_document(&doc);
            self.refresh_sidebar_lists_only();
            self.apply_sync_snapshot(rb::notify_notes_mutated());
            let generation = self.next_save_generation();
            return Box::pin(async move { rb::NotesSaveOutcome::stale(generation) });
        }

        let next_content = apply_title_heading(&self.editor_content, &title);
        self.editor_title = title.clone();
        if next_content == self.editor_content {
            let generation = self.save_generation;
            return Box::pin(async move { rb::NotesSaveOutcome::stale(generation) });
        }
        let (_, preview) = extract_title_and_preview(&self.active_note_id, &next_content);
        let row_title = if title.trim().is_empty() {
            self.active_note_id
                .strip_suffix(".md")
                .unwrap_or(&self.active_note_id)
                .to_string()
        } else {
            title.trim().to_string()
        };
        self.editor_dirty = true;
        self.apply_live_markdown_metrics(next_content.clone(), &row_title, &preview);
        self.schedule_debounced_save(next_content)
    }

    /// Toggles a Markdown task checkbox on `line_index` with 1:1 byte-length preservation
    /// (`[ ]` <-> `[x]`) and stable block keys so editor cursor and preview scroll never jump.
    pub(crate) fn do_toggle_checklist_line(&mut self, line_index: usize) {
        if self.active_note_id.is_empty()
            || !self
                .preview_blocks
                .iter()
                .any(|block| block.is_task && block.line_index == line_index)
        {
            return;
        }
        let toggled = toggle_checkbox_at_line(&self.editor_content, line_index);
        if toggled == self.editor_content {
            return;
        }
        let id = self.active_note_id.clone();
        let _ = self.next_save_generation();
        match rb::save_note_now(&id, &toggled) {
            Ok((doc, sync_snap)) => {
                self.editor_title = doc.title;
                self.editor_content = doc.content;
                self.editor_dirty = false;
                self.word_count = doc.stats.word_count;
                self.char_count = doc.stats.char_count;
                self.completed_tasks = doc.stats.completed_tasks;
                self.total_tasks = doc.stats.total_tasks();
                self.save_status = "saved".to_string();
                for block in &mut self.preview_blocks {
                    if block.is_task && block.line_index == line_index {
                        block.checked = !block.checked;
                        break;
                    }
                }
                self.refresh_sidebar_lists_only();
                self.apply_sync_snapshot(sync_snap);
            }
            Err(err) => {
                self.save_status = "error".to_string();
                self.status_toast = format!("Could not toggle task: {err}");
            }
        }
    }

    pub(crate) fn do_apply_save_outcome(&mut self, outcome: rb::NotesSaveOutcome) {
        if outcome.stale || outcome.generation != self.save_generation {
            return;
        }
        self.apply_sync_snapshot(outcome.sync);
        if outcome.ok {
            self.editor_dirty = false;
            self.save_status = "saved".to_string();
            self.refresh_sidebar_lists_only();
        } else {
            self.save_status = "error".to_string();
            self.status_toast = format!("Auto-save failed: {}", outcome.error);
        }
    }

    /// Synchronously persists any dirty or in-flight 300ms debounced draft before switching notes,
    /// triggering manual save/sync, or closing the floating window.
    pub(crate) fn flush_dirty_draft(&mut self) {
        if (!self.editor_dirty && self.save_status != "saving") || self.active_note_id.is_empty() {
            return;
        }
        let _ = self.next_save_generation();
        let id = self.active_note_id.clone();
        let content = self.editor_content.clone();
        match rb::save_note_now(&id, &content) {
            Ok((doc, sync_snap)) => {
                self.apply_loaded_document(&doc);
                self.refresh_sidebar_lists_only();
                self.apply_sync_snapshot(sync_snap);
            }
            Err(err) => {
                self.save_status = "error".to_string();
                self.status_toast = format!("Save failed: {err}");
            }
        }
    }

    fn apply_live_markdown_metrics(&mut self, content: String, row_title: &str, row_preview: &str) {
        let stats = compute_stats(&content);
        let tags = extract_tags(&content);
        self.preview_blocks = parse_preview_blocks(&content);
        self.editor_content = content;
        self.word_count = stats.word_count;
        self.char_count = stats.char_count;
        self.completed_tasks = stats.completed_tasks;
        self.total_tasks = stats.total_tasks();

        let primary_tag = tags.first().map(|t| format!("#{t}")).unwrap_or_default();
        let tasks_badge = if self.total_tasks > 0 {
            format!("{}/{}", self.completed_tasks, self.total_tasks)
        } else {
            String::new()
        };
        let target_id = self.active_note_id.clone();
        for row in self
            .pinned_notes
            .iter_mut()
            .chain(self.recent_notes.iter_mut())
        {
            if row.id == target_id {
                row.title = row_title.to_string();
                row.preview = row_preview.to_string();
                row.primary_tag = primary_tag;
                row.tasks_badge = tasks_badge;
                break;
            }
        }

        let dir = rb::active_notes_config_dir();
        if let Some(updated) = patch_cached_summary(
            &dir,
            self.summary_cache_epoch,
            &target_id,
            row_title,
            row_preview,
            tags,
            stats,
        ) {
            self.tag_pills = collect_tag_pills(&updated, &self.active_tag);
        }
    }

    fn schedule_debounced_save(&mut self, content: String) -> rb::NotesSaveFuture {
        let generation = self.next_save_generation();
        self.save_status = "saving".to_string();
        rb::schedule_debounced_note_save_async(self.active_note_id.clone(), content, generation)
    }

    fn next_save_generation(&mut self) -> u64 {
        self.save_generation = self.save_generation.saturating_add(1);
        self.save_generation
    }
}

/// Replaces or inserts the top-level `# Heading` line without disturbing body lines.
pub(crate) fn apply_title_heading(content: &str, new_title: &str) -> String {
    let clean_title = new_title.replace(['\r', '\n'], " ");
    let trimmed = clean_title.trim();
    let heading_line = if trimmed.is_empty() {
        "# ".to_string()
    } else {
        format!("# {trimmed}")
    };

    if content.is_empty() {
        return format!("{heading_line}\n\n");
    }

    let mut out = String::with_capacity(content.len() + heading_line.len() + 4);
    let mut replaced = false;
    let mut saw_non_empty = false;
    let bytes = content.as_bytes();
    let mut offset = 0;

    while offset < bytes.len() {
        let start = offset;
        while offset < bytes.len() && bytes[offset] != b'\n' {
            offset += 1;
        }
        let has_lf = offset < bytes.len() && bytes[offset] == b'\n';
        let has_crlf = has_lf && offset > start && bytes[offset - 1] == b'\r';
        let end = if has_crlf { offset - 1 } else { offset };
        if has_lf {
            offset += 1;
        }
        let line = &content[start..end];
        let eol = if has_crlf {
            "\r\n"
        } else if has_lf {
            "\n"
        } else {
            ""
        };

        if !saw_non_empty && !line.trim().is_empty() {
            saw_non_empty = true;
            if is_h1_line(line) {
                out.push_str(&heading_line);
                out.push_str(eol);
                replaced = true;
                continue;
            }
        }
        out.push_str(line);
        out.push_str(eol);
    }

    if replaced {
        out
    } else {
        format!(
            "{heading_line}\n\n{}",
            content.trim_start_matches(['\r', '\n'])
        )
    }
}

fn is_h1_line(line: &str) -> bool {
    let trimmed = line.trim_start();
    trimmed == "#" || trimmed.starts_with("# ") || trimmed.starts_with("#\t")
}
