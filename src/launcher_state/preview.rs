#[allow(unused_imports)]
use super::super::{
    ControlChoiceDisplay, DisplayItem, PathBreadcrumbDisplay, PreviewDirEntryDisplay,
    PreviewGrepLineDisplay, SecondaryActionDisplay, State,
};
#[allow(unused_imports)]
use super::rows::*;
#[allow(unused_imports)]
use super::triggers::*;
#[allow(unused_imports)]
use super::types::*;

impl State {
    pub(crate) fn do_apply_preview(&mut self, snapshot: crate::runtime_bridge::PreviewSnapshot) {
        if snapshot.stale {
            return;
        }
        self.preview_loading = false;
        self.preview_path = snapshot.path;
        self.preview_name = snapshot.name;
        self.preview_kind = snapshot.kind;
        self.preview_icon_category =
            file_icon_category(&self.preview_name, self.preview_kind == "directory").to_string();
        self.preview_language = snapshot.language;
        self.preview_summary = snapshot.summary;
        self.preview_markdown = snapshot.markdown;
        self.preview_truncated = snapshot.truncated;
        self.preview_entries = map_preview_entries(snapshot.entries);
        self.preview_grep_lines = snapshot
            .grep_lines
            .into_iter()
            .map(|line| PreviewGrepLineDisplay {
                line_no: line.line_no,
                before: line.before,
                matched: line.matched,
                after: line.after,
                is_match: line.is_match,
            })
            .collect();
        self.preview_image_path = snapshot.image_path;
        self.preview_width = snapshot.width;
        self.preview_height = snapshot.height;
        self.preview_page = snapshot.page;
        self.preview_page_count = snapshot.page_count;
        self.internal.preview_duration_ms = snapshot.duration_ms;
        self.preview_duration_label = format_preview_duration(snapshot.duration_ms);
        self.overlay_clipboard_image();
        self.sync_nav_flags();
        self.refresh_path_breadcrumbs();
    }
    pub(crate) fn do_step_preview_page(
        &mut self,
        delta: i32,
    ) -> crate::runtime_bridge::PreviewFuture {
        self.shift_preview_page(delta)
    }
    pub(crate) fn shift_preview_page(
        &mut self,
        delta: i32,
    ) -> crate::runtime_bridge::PreviewFuture {
        let count = self.preview_page_count;
        if count == 0 || self.preview_path.is_empty() {
            return crate::runtime_bridge::stale_preview();
        }
        let current = self.preview_page.clamp(1, count);
        let next = if delta < 0 {
            current.saturating_sub(delta.unsigned_abs())
        } else {
            current.saturating_add(delta as u32)
        };
        let clamped = next.clamp(1, count);
        if clamped == self.preview_page {
            return crate::runtime_bridge::stale_preview();
        }
        self.preview_page = clamped;
        self.preview_loading = true;
        crate::runtime_bridge::preview_file_page_async(self.preview_path.clone(), clamped)
    }
    #[cfg(test)]
    pub(crate) fn quick_look_selected(&mut self) {
        self.do_quick_look_selected();
    }
    pub(crate) fn do_quick_look_selected(&mut self) {
        let preview = self.preview_path.trim();
        let selected = self.selected_path.trim();
        let chosen = if self.preview_open && !preview.is_empty() {
            preview
        } else {
            selected
        };
        let _ = crate::runtime_bridge::quick_look_file(chosen);
    }
    #[cfg(test)]
    pub(crate) fn move_down(&mut self) -> crate::runtime_bridge::PreviewFuture {
        self.move_selection(1)
    }
    #[cfg(test)]
    pub(crate) fn move_up(&mut self) -> crate::runtime_bridge::PreviewFuture {
        self.move_selection(-1)
    }
    pub(crate) fn move_selection(
        &mut self,
        direction: i32,
    ) -> crate::runtime_bridge::PreviewFuture {
        let len = self.items.len();
        if len == 0 {
            return crate::runtime_bridge::stale_preview();
        }
        let previous = self.selected_index.min(len - 1);
        let next = if direction > 0 {
            (previous + 1).min(len - 1)
        } else if direction < 0 {
            previous.saturating_sub(1)
        } else {
            previous
        };
        if next == previous {
            return crate::runtime_bridge::stale_preview();
        }
        self.selected_index = next;
        self.sync_selection();
        self.capture_visible_origin();
        self.maybe_load_selected_preview(false)
    }
    pub(crate) fn do_select_index(&mut self, idx: usize) -> crate::runtime_bridge::PreviewFuture {
        if idx < self.items.len() {
            self.selected_index = idx;
            self.sync_selection();
            return self.maybe_load_selected_preview(false);
        }
        crate::runtime_bridge::stale_preview()
    }
    /// Explicitly opens the right-hand preview pane (folder contents or syntax-highlighted file)
    /// when pressing `→` / `⌘→` / `⌘P` on a file or directory.
    pub(crate) fn do_preview_selected(&mut self) -> crate::runtime_bridge::PreviewFuture {
        if self.selected_path.is_empty() {
            return crate::runtime_bridge::stale_preview();
        }
        self.preview_open = true;
        self.sync_nav_flags();
        self.maybe_load_selected_preview(true)
    }
    pub(crate) fn do_open_preview_entry(
        &mut self,
        path: String,
    ) -> crate::runtime_bridge::LeapFuture {
        let is_dir = self
            .preview_entries
            .iter()
            .find(|entry| entry.path == path)
            .map(|entry| entry.is_dir)
            .unwrap_or_else(|| std::path::Path::new(&path).is_dir());
        if is_dir {
            let future = self.do_open_preview_dir(path);
            Box::pin(async move { crate::runtime_bridge::LeapOutcome::Search(future.await) })
        } else {
            let future = self.do_preview_specific_file(path);
            Box::pin(async move { crate::runtime_bridge::LeapOutcome::Preview(future.await) })
        }
    }
    /// Opens a directory clicked inside the folder preview pane, or previews a clicked file.
    pub(crate) fn do_open_preview_dir(
        &mut self,
        path: String,
    ) -> crate::runtime_bridge::SearchFuture {
        let raw = spark_core::files::shorten_home_path(&path);
        let shortened = if spark_core::files::is_windows_drive_path(&raw) {
            raw.replace('\\', "/")
        } else {
            raw
        };
        let next = if shortened.ends_with('/') {
            shortened
        } else {
            format!("{shortened}/")
        };
        self.remember_current();
        self.preview_open = true;
        self.internal.keyword_expanded = false;
        self.commit_query(next)
    }
    /// Jumps via a right-column Leap key (`Q..V`) when the directory preview pane is active.
    pub(crate) fn do_jump_preview_entry(
        &mut self,
        index: usize,
    ) -> crate::runtime_bridge::SearchFuture {
        if !self.preview_open || self.preview_kind != "directory" {
            return crate::runtime_bridge::stale_search();
        }
        let Some(entry) = self.preview_entries.get(index).cloned() else {
            return crate::runtime_bridge::stale_search();
        };
        if entry.is_dir {
            return self.do_open_preview_dir(entry.path);
        }
        let parent = std::path::Path::new(&entry.path)
            .parent()
            .map(|dir| dir.to_string_lossy().into_owned())
            .filter(|dir| !dir.is_empty())
            .unwrap_or_else(|| self.preview_path.clone());
        if parent.is_empty() {
            return crate::runtime_bridge::stale_search();
        }
        self.internal.pending_select_path = entry.path;
        self.do_open_preview_dir(parent)
    }
    pub(crate) fn do_preview_specific_file(
        &mut self,
        path: String,
    ) -> crate::runtime_bridge::PreviewFuture {
        self.preview_open = true;
        self.preview_loading = true;
        self.preview_path = path.clone();
        self.sync_nav_flags();
        self.refresh_path_breadcrumbs();
        crate::runtime_bridge::load_preview_async(path)
    }
    /// Opens an ancestor from the path bar. Directories (trailing `/`) are browsed.
    /// A final file segment is selected when it is on screen, otherwise previewed.
    pub(crate) fn do_open_breadcrumb_path(
        &mut self,
        path: String,
    ) -> crate::runtime_bridge::SearchFuture {
        let trimmed = path.trim();
        if trimmed.is_empty() {
            return crate::runtime_bridge::stale_search();
        }
        let directory = trimmed == "/"
            || trimmed == "~"
            || trimmed == "~/"
            || trimmed.ends_with('/')
            || trimmed.ends_with('\\');
        if directory {
            let next = if trimmed == "~" {
                "~/".to_string()
            } else {
                trimmed.to_string()
            };
            self.remember_current();
            self.preview_open = true;
            self.internal.keyword_expanded = false;
            return self.commit_query(next);
        }
        if let Some(index) = self.items.iter().position(|item| {
            !item.path.is_empty() && spark_core::files::equivalent_paths(&item.path, trimmed)
        }) {
            if index != self.selected_index {
                self.remember_current();
                self.selected_index = index;
                self.sync_selection();
            }
            self.preview_open = true;
            self.sync_nav_flags();
            return crate::runtime_bridge::stale_search();
        }
        self.remember_current();
        self.preview_open = true;
        self.internal.keyword_expanded = false;
        self.commit_query(trimmed.to_string())
    }
}
