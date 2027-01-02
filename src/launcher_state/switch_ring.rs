#[allow(unused_imports)]
use super::super::{
    ControlChoiceDisplay, DisplayItem, ModePillDisplay, PathBreadcrumbDisplay,
    PreviewDirEntryDisplay, QueryToggleDisplay, SecondaryActionDisplay, State,
};
#[allow(unused_imports)]
use super::switch_plan::*;
#[allow(unused_imports)]
use super::triggers::*;
type ViewCatalog = Option<(String, String, Vec<(String, String)>)>;

pub(crate) fn format_shortcut_hint(leap_key: &str, is_macos: bool) -> String {
    if is_macos {
        format!("⌥{leap_key}")
    } else {
        format!("Alt+{leap_key}")
    }
}

pub(crate) fn toggle_tooltip(label: &str, leap_key: &str, is_macos: bool) -> String {
    format!("{label} ({})", format_shortcut_hint(leap_key, is_macos))
}

impl State {
    pub(crate) fn do_cycle_mode(&mut self, delta: i32) -> crate::runtime_bridge::SearchFuture {
        if delta == 0 || self.show_action_drawer {
            return crate::runtime_bridge::stale_search();
        }
        if let Some(query) = self.cycled_ring_query(delta) {
            return self.commit_query(query);
        }
        if let Some(query) = self.cycled_view_query(delta) {
            return self.commit_query(query);
        }
        crate::runtime_bridge::stale_search()
    }

    pub(crate) fn do_select_mode(&mut self, id: String) -> crate::runtime_bridge::SearchFuture {
        if id == "__clear_context_path__" {
            return self.do_clear_context_path();
        }
        if self.show_action_drawer {
            return crate::runtime_bridge::stale_search();
        }
        if let Some(query) = self.selected_ring_query(&id) {
            return self.commit_query(query);
        }
        if let Some(query) = self.selected_view_query(&id) {
            return self.commit_query(query);
        }
        crate::runtime_bridge::stale_search()
    }

    pub(crate) fn do_toggle_query_flag(
        &mut self,
        slot: usize,
    ) -> crate::runtime_bridge::SearchFuture {
        if !self.is_live_grep() {
            return crate::runtime_bridge::stale_search();
        }
        match slot {
            0 => self.internal.grep_case = !self.internal.grep_case,
            1 => self.internal.grep_word = !self.internal.grep_word,
            2 => self.internal.grep_regex = !self.internal.grep_regex,
            3 => self.internal.grep_ignored = !self.internal.grep_ignored,
            _ => return crate::runtime_bridge::stale_search(),
        }
        let clean = if self.query.trim().is_empty() {
            "rg ".to_string()
        } else {
            self.query.clone()
        };
        self.commit_query(clean)
    }

    #[cfg(test)]
    pub(crate) fn clear_context_path(&mut self) -> crate::runtime_bridge::SearchFuture {
        self.do_clear_context_path()
    }

    pub(crate) fn do_clear_context_path(&mut self) -> crate::runtime_bridge::SearchFuture {
        if self.internal.ring_dir.is_empty() {
            return crate::runtime_bridge::stale_search();
        }
        self.internal.ring_dir.clear();
        crate::runtime_bridge::clear_directory_context();
        let clean = if self.query.trim().is_empty() {
            "rg ".to_string()
        } else {
            self.query.clone()
        };
        self.commit_query(clean)
    }

    pub(crate) fn prepare_committed_query(&mut self, next: String) -> String {
        let resolved = crate::runtime_bridge::lookup_trigger_meta(&next);
        let keyword = if resolved.kind == "none" && !self.internal.trigger_keyword.is_empty() {
            self.internal.trigger_keyword.clone()
        } else {
            resolved.keyword
        };
        if !keyword.eq_ignore_ascii_case("rg") {
            return next;
        }
        let argument = strip_keyword(&next, &keyword);
        let Some((dir, pattern)) = split_leading_path(&argument) else {
            return next;
        };
        self.internal.ring_dir = display_dir(&dir);
        join_keyword(&keyword, &pattern)
    }

    pub(crate) fn compose_engine_query(&self) -> String {
        if !self.is_live_grep() {
            return self.query.clone();
        }
        let keyword = if self.internal.trigger_keyword.is_empty() {
            "rg"
        } else {
            self.internal.trigger_keyword.as_str()
        };
        compose_grep_query(
            keyword,
            &self.internal.ring_dir,
            &self.query_input,
            self.grep_flags(),
        )
    }

    pub(crate) fn reconcile_surface(&mut self) {
        self.capture_ring_dir();
        if !self.internal.ring_dir.is_empty() && self.on_directory_ring() {
            crate::runtime_bridge::set_directory_context(&self.internal.ring_dir);
        }
        self.context_path_pill = if self.is_live_grep() {
            self.internal.ring_dir.clone()
        } else {
            String::new()
        };
        self.sync_query_toggles();
        self.sync_mode_pills();
    }

    fn capture_ring_dir(&mut self) {
        if self.trigger_kind == "files" {
            let (dir, _) = split_files_query(&self.query);
            self.internal.ring_dir = if dir.is_empty() {
                String::new()
            } else {
                display_dir(&dir)
            };
            return;
        }
        if self.is_live_grep() || self.active_trigger_in_active_dir_ring() {
            if self.internal.ring_dir.is_empty()
                && let Some(dir) = crate::runtime_bridge::active_directory_display()
            {
                self.internal.ring_dir = display_dir(&dir);
            }
            return;
        }
        self.internal.ring_dir.clear();
    }

    fn active_trigger_in_active_dir_ring(&self) -> bool {
        let dir_raw = if !self.internal.ring_dir.is_empty() {
            self.internal.ring_dir.clone()
        } else if let Some(dir) = crate::runtime_bridge::active_directory_display() {
            dir
        } else {
            return false;
        };
        let dir = crate::runtime_bridge::expand_context_path(&dir_raw);
        let tools = crate::runtime_bridge::directory_ring_tools(&dir);
        self.trigger_matches_ring(&tools)
    }

    fn trigger_matches_ring(&self, tools: &[crate::runtime_bridge::RingTool]) -> bool {
        if self.trigger_kind == "files" {
            return true;
        }
        let kw = self.internal.trigger_keyword.as_str();
        let kind = self.trigger_kind.as_str();
        tools.iter().any(|tool| {
            (!kw.is_empty()
                && (tool.keyword.eq_ignore_ascii_case(kw) || tool.id.eq_ignore_ascii_case(kw)))
                || (!kind.is_empty() && tool.id.eq_ignore_ascii_case(kind))
        })
    }

    fn on_directory_ring(&self) -> bool {
        if self.trigger_kind == "files" || self.is_live_grep() {
            return true;
        }
        self.active_trigger_in_active_dir_ring()
    }

    fn is_live_grep(&self) -> bool {
        self.internal.trigger_keyword.eq_ignore_ascii_case("rg") || self.trigger_kind == "live-grep"
    }

    fn grep_flags(&self) -> GrepFlags {
        GrepFlags {
            case_sensitive: self.internal.grep_case,
            word: self.internal.grep_word,
            regex: self.internal.grep_regex,
            ignored: self.internal.grep_ignored,
        }
    }

    fn cycled_ring_query(&self, delta: i32) -> Option<String> {
        let tools = self.ring_tools()?;
        if tools.len() < 2 {
            return None;
        }
        let current = self.active_ring_id(&tools);
        let index = tools
            .iter()
            .position(|tool| tool.id == current)
            .unwrap_or(0);
        let next = (index as i32 + delta).rem_euclid(tools.len() as i32) as usize;
        Some(self.query_for_ring_tool(&tools[next]))
    }

    fn selected_ring_query(&self, id: &str) -> Option<String> {
        let tools = self.ring_tools()?;
        let tool = tools.into_iter().find(|tool| tool.id == id)?;
        Some(self.query_for_ring_tool(&tool))
    }

    fn ring_tools(&self) -> Option<Vec<crate::runtime_bridge::RingTool>> {
        if self.internal.ring_dir.is_empty() || !self.on_directory_ring() {
            return None;
        }
        let dir = crate::runtime_bridge::expand_context_path(&self.internal.ring_dir);
        let tools = crate::runtime_bridge::directory_ring_tools(&dir);
        if tools.len() < 2 { None } else { Some(tools) }
    }

    fn active_ring_id(&self, tools: &[crate::runtime_bridge::RingTool]) -> String {
        if self.trigger_kind == "files" {
            return "files".to_string();
        }
        let kw = self.internal.trigger_keyword.as_str();
        let kind = self.trigger_kind.as_str();
        tools
            .iter()
            .find(|tool| {
                (!kw.is_empty()
                    && (tool.keyword.eq_ignore_ascii_case(kw) || tool.id.eq_ignore_ascii_case(kw)))
                    || (!kind.is_empty() && tool.id.eq_ignore_ascii_case(kind))
            })
            .map(|tool| tool.id.clone())
            .unwrap_or_else(|| "files".to_string())
    }

    fn query_for_ring_tool(&self, tool: &crate::runtime_bridge::RingTool) -> String {
        let filter = self.ring_filter();
        if tool.id == "files" || tool.keyword.is_empty() {
            return files_query(&self.internal.ring_dir, &filter);
        }
        join_keyword(&tool.keyword, &filter)
    }

    fn ring_filter(&self) -> String {
        if self.trigger_kind == "files" {
            split_files_query(&self.query).1
        } else {
            self.query_input.clone()
        }
    }

    fn cycled_view_query(&self, delta: i32) -> Option<String> {
        let (keyword, default_id, modes) = self.view_catalog()?;
        if modes.len() < 2 {
            return None;
        }
        let argument = strip_keyword(&self.query, &keyword);
        Some(cycle_view_query(
            &keyword,
            &argument,
            &modes,
            &default_id,
            delta,
        ))
    }

    fn selected_view_query(&self, id: &str) -> Option<String> {
        let (keyword, default_id, modes) = self.view_catalog()?;
        if !modes.iter().any(|(mode_id, _)| mode_id == id) {
            return None;
        }
        let argument = strip_keyword(&self.query, &keyword);
        let (_, filter) = split_view_argument(&argument, &modes, &default_id);
        Some(compose_view_query(&keyword, id, &default_id, &filter))
    }

    fn view_catalog(&self) -> ViewCatalog {
        if !self.internal.ring_dir.is_empty() && self.on_directory_ring() {
            return None;
        }
        let keyword = self.internal.trigger_keyword.clone();
        if keyword.is_empty() {
            return None;
        }
        let (default_id, modes) = crate::runtime_bridge::view_modes_for_trigger(&keyword)?;
        Some((keyword, default_id, modes))
    }

    fn sync_query_toggles(&mut self) {
        if !self.is_live_grep() {
            self.query_toggles.clear();
            return;
        }
        let is_macos = cfg!(target_os = "macos");
        let flags = [
            ("case", "Aa", "Case sensitive", "Q", self.internal.grep_case),
            ("word", "\\b", "Whole word", "W", self.internal.grep_word),
            ("regex", ".*", "Regex mode", "E", self.internal.grep_regex),
            (
                "ignored",
                ".git",
                "Include ignored & hidden",
                "R",
                self.internal.grep_ignored,
            ),
        ];
        self.query_toggles = flags
            .into_iter()
            .map(|(id, label, desc, leap_key, enabled)| QueryToggleDisplay {
                id: id.to_string(),
                label: label.to_string(),
                tooltip: toggle_tooltip(desc, leap_key, is_macos),
                leap_key: leap_key.to_string(),
                enabled,
            })
            .collect();
    }

    fn sync_mode_pills(&mut self) {
        if let Some(tools) = self.ring_tools() {
            let active = self.active_ring_id(&tools);
            self.mode_pills = tools
                .into_iter()
                .map(|tool| ModePillDisplay {
                    active: tool.id == active,
                    id: tool.id,
                    label: tool.label,
                })
                .collect();
            return;
        }
        let Some((keyword, default_id, modes)) = self.view_catalog() else {
            self.mode_pills.clear();
            return;
        };
        if modes.len() < 2 {
            self.mode_pills.clear();
            return;
        }
        let argument = strip_keyword(&self.query, &keyword);
        let (active, _) = split_view_argument(&argument, &modes, &default_id);
        self.mode_pills = modes
            .into_iter()
            .map(|(id, label)| ModePillDisplay {
                active: id == active,
                id,
                label,
            })
            .collect();
    }
}

#[cfg(test)]
#[path = "switch_ring_tests.rs"]
mod tests;
