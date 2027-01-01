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
    pub(crate) fn do_jump_visible_digit(
        &mut self,
        digit: usize,
    ) -> crate::runtime_bridge::PreviewFuture {
        if !(1..=9).contains(&digit) {
            return crate::runtime_bridge::stale_preview();
        }
        let index = self.visible_first_index.saturating_add(digit - 1);
        self.jump_to_index(index, true)
    }
    pub(crate) fn do_jump_edge(&mut self, last: bool) -> crate::runtime_bridge::PreviewFuture {
        if last {
            self.do_jump_last()
        } else {
            self.do_jump_first()
        }
    }
    #[cfg(test)]
    pub(crate) fn jump_first(&mut self) -> crate::runtime_bridge::PreviewFuture {
        self.do_jump_first()
    }
    #[cfg(test)]
    pub(crate) fn jump_last(&mut self) -> crate::runtime_bridge::PreviewFuture {
        self.do_jump_last()
    }
    pub(crate) fn do_jump_first(&mut self) -> crate::runtime_bridge::PreviewFuture {
        let future = self.jump_to_index(0, true);
        self.recompute_visible_edge(0);
        future
    }
    pub(crate) fn do_jump_last(&mut self) -> crate::runtime_bridge::PreviewFuture {
        if self.items.is_empty() {
            return crate::runtime_bridge::stale_preview();
        }
        let index = self.items.len() - 1;
        let future = self.jump_to_index(index, true);
        self.recompute_visible_edge(index);
        future
    }
    pub(crate) fn do_jump_history(&mut self, delta: i32) -> crate::runtime_bridge::SearchFuture {
        if delta < 0 {
            self.do_jump_back()
        } else if delta > 0 {
            self.do_jump_forward()
        } else {
            crate::runtime_bridge::stale_search()
        }
    }
    pub(crate) fn do_jump_back(&mut self) -> crate::runtime_bridge::SearchFuture {
        let here = self.current_jump_entry();
        let anchored = self.internal.jump_list.get(self.internal.jump_cursor) != Some(&here);
        let had_history = !self.internal.jump_list.is_empty();
        if anchored {
            self.anchor_current();
            if !had_history {
                return crate::runtime_bridge::stale_search();
            }
        }
        if self.internal.jump_cursor == 0 || self.internal.jump_list.is_empty() {
            return crate::runtime_bridge::stale_search();
        }
        self.internal.jump_cursor -= 1;
        let entry = self.internal.jump_list[self.internal.jump_cursor].clone();
        self.restore_jump(entry)
    }
    pub(crate) fn do_jump_forward(&mut self) -> crate::runtime_bridge::SearchFuture {
        if self.internal.jump_cursor + 1 >= self.internal.jump_list.len() {
            return crate::runtime_bridge::stale_search();
        }
        self.internal.jump_cursor += 1;
        let entry = self.internal.jump_list[self.internal.jump_cursor].clone();
        self.restore_jump(entry)
    }
    pub(crate) fn do_page_move(&mut self, delta: i32) -> crate::runtime_bridge::PreviewFuture {
        let full = FULL_PAGE_ROWS as i32;
        let half = HALF_PAGE_ROWS as i32;
        match delta {
            value if value == full => self.scroll_results_page(1, 1.0),
            value if value == -full => self.scroll_results_page(-1, 1.0),
            value if value == half => self.scroll_results_page(1, 0.5),
            value if value == -half => self.scroll_results_page(-1, 0.5),
            value if value > 0 => self.scroll_results_page(1, 1.0),
            value if value < 0 => self.scroll_results_page(-1, 1.0),
            _ => crate::runtime_bridge::stale_preview(),
        }
    }
    pub(crate) fn do_scroll_preview(&mut self, delta: i32) {
        let Some(handle) = draki_gpui_core::scroll_handle_by_id("spark-preview-body") else {
            return;
        };
        let offset_y = f32::from(handle.offset().y);
        let max_offset_y = f32::from(handle.max_offset().y).abs();
        let next = (offset_y - delta as f32).clamp(-max_offset_y, 0.0);
        handle.set_offset(gpui::point(handle.offset().x, gpui::px(next)));
    }
    pub(crate) fn capture_visible_origin(&mut self) {
        if let Some(index) = live_first_visible_index() {
            self.visible_first_index = index;
        }
    }
    pub(crate) fn recompute_visible_edge(&mut self, index: usize) {
        let len = self.items.len();
        if len == 0 {
            self.visible_first_index = 0;
            return;
        }
        self.visible_first_index = live_first_visible_index().unwrap_or(index).min(len - 1);
    }
    pub(crate) fn scroll_results_page(
        &mut self,
        direction: i32,
        fraction: f32,
    ) -> crate::runtime_bridge::PreviewFuture {
        let len = self.items.len();
        if len == 0 {
            return crate::runtime_bridge::stale_preview();
        }
        let rows = if fraction < 1.0 {
            HALF_PAGE_ROWS
        } else {
            FULL_PAGE_ROWS
        };
        let delta = if direction < 0 {
            -(rows as i32)
        } else {
            rows as i32
        };
        let next = (self.selected_index as i32 + delta).clamp(0, (len - 1) as i32) as usize;
        self.visible_first_index = next;
        if next != self.selected_index {
            self.selected_index = next;
            self.sync_selection();
        }
        self.maybe_load_selected_preview(false)
    }
    pub(crate) fn jump_to_index(
        &mut self,
        index: usize,
        record: bool,
    ) -> crate::runtime_bridge::PreviewFuture {
        if index >= self.items.len() {
            return crate::runtime_bridge::stale_preview();
        }
        if record && index != self.selected_index {
            self.remember_current();
        }
        self.selected_index = index;
        self.sync_selection();
        self.capture_visible_origin();
        self.maybe_load_selected_preview(false)
    }
    pub(crate) fn current_jump_entry(&self) -> JumpEntry {
        JumpEntry {
            query: self.query.clone(),
            selected_id: self
                .items
                .get(self.selected_index)
                .map(|item| item.id.clone())
                .unwrap_or_default(),
        }
    }
    pub(crate) fn remember_current(&mut self) {
        if self.internal.jump_nav {
            return;
        }
        let here = self.current_jump_entry();
        if self.internal.jump_cursor < self.internal.jump_list.len() {
            self.internal
                .jump_list
                .truncate(self.internal.jump_cursor + 1);
        }
        if self.internal.jump_list.last() == Some(&here) {
            self.internal.jump_cursor = self.internal.jump_list.len().saturating_sub(1);
            return;
        }
        self.internal.jump_list.push(here);
        self.trim_jump_list();
        self.internal.jump_cursor = self.internal.jump_list.len().saturating_sub(1);
    }
    pub(crate) fn anchor_current(&mut self) {
        if self.internal.jump_nav {
            return;
        }
        let here = self.current_jump_entry();
        if self.internal.jump_list.get(self.internal.jump_cursor) == Some(&here) {
            return;
        }
        if self.internal.jump_cursor < self.internal.jump_list.len() {
            self.internal
                .jump_list
                .truncate(self.internal.jump_cursor + 1);
        }
        if self.internal.jump_list.last() != Some(&here) {
            self.internal.jump_list.push(here);
            self.trim_jump_list();
        }
        self.internal.jump_cursor = self.internal.jump_list.len().saturating_sub(1);
    }
    pub(crate) fn push_past_location(&mut self, past: JumpEntry) {
        if self.internal.jump_nav {
            return;
        }
        let here = self.current_jump_entry();
        if past == here {
            return;
        }
        if self.internal.jump_cursor < self.internal.jump_list.len() {
            self.internal
                .jump_list
                .truncate(self.internal.jump_cursor + 1);
        }
        if self.internal.jump_list.last() != Some(&past) {
            self.internal.jump_list.push(past);
        }
        if self.internal.jump_list.last() != Some(&here) {
            self.internal.jump_list.push(here);
        }
        self.trim_jump_list();
        self.internal.jump_cursor = self.internal.jump_list.len().saturating_sub(1);
    }
    pub(crate) fn trim_jump_list(&mut self) {
        if self.internal.jump_list.len() <= JUMP_LIMIT {
            return;
        }
        let drop_count = self.internal.jump_list.len() - JUMP_LIMIT;
        self.internal.jump_list.drain(0..drop_count);
        self.internal.jump_cursor = self.internal.jump_cursor.saturating_sub(drop_count);
    }
    pub(crate) fn restore_jump(&mut self, entry: JumpEntry) -> crate::runtime_bridge::SearchFuture {
        if entry.query == self.query {
            self.internal.pending_jump_id.clear();
            if let Some(index) = self
                .items
                .iter()
                .position(|item| item.id == entry.selected_id)
            {
                self.selected_index = index;
                self.sync_selection();
                self.capture_visible_origin();
            }
            return crate::runtime_bridge::stale_search();
        }
        self.internal.pending_jump_id = entry.selected_id;
        self.internal.jump_nav = true;
        self.internal.keyword_expanded = false;
        self.commit_query(entry.query)
    }
}

fn live_first_visible_index() -> Option<usize> {
    let handle = draki_gpui_core::scroll_handle_by_id("spark-results")?;
    let bounds = handle.bounds();
    let top = f32::from(bounds.top());
    let bottom = f32::from(bounds.bottom());
    if bottom - top <= 1.0 || handle.children_count() == 0 {
        return None;
    }
    let offset_y = f32::from(handle.offset().y);
    (0..handle.children_count()).find(|&index| {
        handle.bounds_for_item(index).is_some_and(|row| {
            let visible_top = (f32::from(row.top()) + offset_y).max(top);
            let visible_bottom = (f32::from(row.bottom()) + offset_y).min(bottom);
            visible_bottom - visible_top > 1.0
        })
    })
}
