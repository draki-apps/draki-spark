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
    pub(crate) fn maybe_load_selected_preview(
        &mut self,
        force: bool,
    ) -> crate::runtime_bridge::PreviewFuture {
        if self.selected_path.is_empty() {
            return self.maybe_load_rich_text_preview(force);
        }
        let grep_target = self
            .items
            .get(self.selected_index)
            .and_then(|item| crate::runtime_bridge::parse_grep_item_id(&item.id));
        let auto_preview = grep_target.is_some()
            || self
                .items
                .get(self.selected_index)
                .is_some_and(|item| item.icon_key == "qrcode");
        if !self.selected_can_preview && !auto_preview {
            self.clear_preview();
            return crate::runtime_bridge::stale_preview();
        }
        let should_preview = force
            || self.preview_open
            || self.trigger_kind == "files"
            || self.trigger_kind == "live-grep"
            || auto_preview;
        if !should_preview {
            self.sync_nav_flags();
            return crate::runtime_bridge::stale_preview();
        }
        self.preview_open = true;
        let focus_key = match &grep_target {
            Some((path, line, col)) => format!(
                "grep:{path}#{line}:{col}:{}:{}:{}:{}",
                self.query_input,
                self.internal.grep_case,
                self.internal.grep_word,
                self.internal.grep_regex
            ),
            None => self.selected_path.clone(),
        };
        if !force && self.internal.preview_focus_key == focus_key && !self.preview_loading {
            self.sync_nav_flags();
            return crate::runtime_bridge::stale_preview();
        }
        self.preview_loading = true;
        self.internal.preview_focus_key = focus_key;
        self.preview_path = self.selected_path.clone();
        if let Some(item) = self.items.get(self.selected_index) {
            self.preview_name = item.title.clone();
            let is_qr = item.icon_key == "qrcode";
            let is_inline_image = is_qr || clipboard_image_on_disk(&item.kind, &item.path);
            self.preview_kind = if grep_target.is_some() {
                "grep".to_string()
            } else if matches!(item.kind.as_str(), "folder" | "directory") {
                "directory".to_string()
            } else if is_inline_image {
                "image".to_string()
            } else {
                "code".to_string()
            };
            if is_inline_image {
                self.preview_image_path = item.path.clone();
                if is_qr {
                    self.preview_markdown.clear();
                } else if self.preview_markdown.trim().is_empty()
                    && !item.preview_text.trim().is_empty()
                {
                    self.preview_markdown = item.preview_text.clone();
                }
            }
            self.preview_icon_category = if item.icon_category.is_empty() {
                file_icon_category(
                    if grep_target.is_some() {
                        &item.path
                    } else {
                        &item.title
                    },
                    matches!(item.kind.as_str(), "folder" | "directory"),
                )
                .to_string()
            } else {
                item.icon_category.clone()
            };
        }
        self.sync_nav_flags();
        self.refresh_path_breadcrumbs();
        if let Some((path, line, col)) = grep_target {
            return crate::runtime_bridge::load_grep_preview_async(
                path,
                line,
                col,
                self.query_input.clone(),
                crate::runtime_bridge::GrepMatchOptions::new(
                    self.internal.grep_case,
                    self.internal.grep_word,
                    self.internal.grep_regex,
                ),
            );
        }
        crate::runtime_bridge::load_preview_async(self.selected_path.clone())
    }
    pub(crate) fn overlay_clipboard_image(&mut self) {
        if !clipboard_image_on_disk(&self.selected_kind, &self.selected_path)
            && !clipboard_image_on_disk(&self.selected_kind, &self.preview_path)
        {
            return;
        }
        let disk = if std::path::Path::new(self.preview_path.trim()).is_file() {
            self.preview_path.clone()
        } else {
            self.selected_path.clone()
        };
        if self.preview_image_path.is_empty() {
            self.preview_image_path = disk;
            self.preview_kind = "image".to_string();
        }
        if self.preview_markdown.trim().is_empty()
            && !self.internal.selected_preview.trim().is_empty()
        {
            self.preview_markdown = self.internal.selected_preview.clone();
        }
    }
    pub(crate) fn clear_preview(&mut self) {
        self.preview_open = false;
        self.preview_loading = false;
        self.preview_path.clear();
        self.preview_name.clear();
        self.preview_kind.clear();
        self.preview_icon_category.clear();
        self.preview_language.clear();
        self.preview_summary.clear();
        self.preview_markdown.clear();
        self.preview_truncated = false;
        self.preview_entries.clear();
        self.preview_grep_lines.clear();
        self.internal.preview_focus_key.clear();
        self.preview_image_path.clear();
        self.preview_width = 0;
        self.preview_height = 0;
        self.preview_page = 0;
        self.preview_page_count = 0;
        self.internal.preview_duration_ms = 0;
        self.preview_duration_label.clear();
        self.can_quick_look = false;
        self.sync_nav_flags();
        self.refresh_path_breadcrumbs();
    }
    pub(crate) fn sync_selection(&mut self) {
        if self.items.is_empty() {
            self.selected_index = 0;
            self.clear_selected_details();
            self.sync_nav_flags();
            self.refresh_path_breadcrumbs();
            self.rebuild_drawer();
            return;
        }
        if self.selected_index >= self.items.len() {
            self.selected_index = self.items.len() - 1;
        }
        let (
            path,
            preview,
            kind,
            autocomplete,
            action,
            label,
            can_reveal,
            can_preview,
            can_copy_path,
            secondary,
            control_kind,
        ) = {
            let item = &self.items[self.selected_index];
            let footer = selection_footer(item);
            (
                item.path.clone(),
                item.preview_text.clone(),
                item.kind.clone(),
                item.autocomplete.clone(),
                footer.primary_action,
                footer.primary_label,
                footer.can_reveal,
                footer.can_preview,
                footer.can_copy_path,
                item.secondary_actions.clone(),
                item.control_kind.clone(),
            )
        };
        self.selected_path = path;
        self.internal.selected_preview = preview;
        self.selected_kind = kind;
        self.internal.selected_autocomplete = autocomplete;
        self.internal.selected_primary_action = action;
        self.selected_primary_label = label;
        self.internal.selected_can_reveal = can_reveal;
        self.selected_can_preview = can_preview;
        self.internal.selected_can_copy_path = can_copy_path;
        self.selected_actions = secondary;
        self.internal.selected_control_kind = control_kind;
        self.sync_nav_flags();
        self.refresh_path_breadcrumbs();
        self.rebuild_drawer();
    }
    pub(crate) fn refresh_path_breadcrumbs(&mut self) {
        let (path, kind, name) = if !self.preview_path.is_empty() {
            (
                self.preview_path.clone(),
                self.preview_kind.clone(),
                self.preview_name.clone(),
            )
        } else {
            (
                self.selected_path.clone(),
                self.selected_kind.clone(),
                String::new(),
            )
        };
        let last_is_file = displayed_path_is_file(&path, &kind, &name);
        self.path_breadcrumbs = build_path_breadcrumbs(&path, last_is_file);
    }
    pub(crate) fn matched_select_index(
        select_path: &Option<String>,
        items: &[DisplayItem],
    ) -> Option<usize> {
        let path = select_path.as_deref().filter(|path| !path.is_empty())?;
        items.iter().position(|item| {
            !item.path.is_empty() && spark_core::files::equivalent_paths(&item.path, path)
        })
    }
    pub(crate) fn clear_selected_details(&mut self) {
        self.selected_path.clear();
        self.internal.selected_preview.clear();
        self.selected_kind.clear();
        self.internal.selected_autocomplete.clear();
        self.internal.selected_primary_action.clear();
        self.selected_primary_label.clear();
        self.internal.selected_can_reveal = false;
        self.selected_can_preview = false;
        self.internal.selected_can_copy_path = false;
        self.selected_actions.clear();
        self.internal.selected_control_kind.clear();
    }
    pub(crate) fn sync_nav_flags(&mut self) {
        let has_path = !self.selected_path.is_empty();
        let preview_matches = self.preview_open && self.preview_path == self.selected_path;
        self.can_preview_right = self.selected_can_preview && !preview_matches;
        self.can_drill_right = (has_path
            && matches!(self.selected_kind.as_str(), "folder" | "directory")
            && preview_matches
            && !self.internal.selected_autocomplete.is_empty())
            || (!has_path
                && self.query_input.is_empty()
                && !self.internal.selected_autocomplete.is_empty());
        self.can_step_left = self.preview_open
            || (self.trigger_kind == "files" && parent_browse_query(&self.query).is_some())
            || (self.query_input.is_empty() && self.trigger_kind != "none");
        self.can_quick_look = cfg!(target_os = "macos")
            && quick_look_supported_on_os(
                std::env::consts::OS,
                self.preview_open,
                std::path::Path::new(self.preview_path.trim()).is_file(),
            );
        self.rebuild_leap_actions();
    }
}

pub(crate) fn quick_look_supported_on_os(os: &str, preview_open: bool, is_file: bool) -> bool {
    os == "macos" && preview_open && is_file
}
