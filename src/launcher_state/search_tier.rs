use super::super::{DisplayItem, State};
use super::rows::map_items;
use super::types::TriggerChrome;

fn hash_fields<'a>(len: usize, fields: impl IntoIterator<Item = &'a str>) -> (usize, u64) {
    let h = fields
        .into_iter()
        .fold(0xcbf2_9ce4_8422_2325_u64, |mut acc, s| {
            for &b in s.as_bytes() {
                acc = (acc ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
            }
            (acc ^ 0xff).wrapping_mul(0x0100_0000_01b3)
        });
    (len, h)
}

fn digest_display_ids(items: &[DisplayItem]) -> (usize, u64) {
    hash_fields(items.len(), items.iter().map(|i| i.id.as_str()))
}

fn digest_content_eq(left: &[DisplayItem], right: &[crate::runtime_bridge::SnapshotItem]) -> bool {
    let l = hash_fields(
        left.len(),
        left.iter().flat_map(|i| {
            [
                i.id.as_str(),
                &i.title,
                &i.subtitle,
                &i.badge,
                &i.preview_text,
            ]
        }),
    );
    let r = hash_fields(
        right.len(),
        right.iter().flat_map(|i| {
            [
                i.id.as_str(),
                &i.title,
                &i.subtitle,
                &i.badge,
                &i.preview_text,
            ]
        }),
    );
    l == r
}

impl State {
    pub(super) fn is_superseded_generation(generation: u64) -> bool {
        generation != 0 && !crate::runtime_bridge::is_latest_search_generation(generation)
    }

    pub(super) fn is_already_painted_tier1(
        &self,
        s: &crate::runtime_bridge::SearchSnapshot,
    ) -> bool {
        !self.searching
            && s.generation != 0
            && s.query == self.internal.engine_query
            && s.trigger_kind == self.trigger_kind
            && s.buffer_count == self.buffer_count
            && s.select_path.is_none()
            && self.internal.pending_select_path.is_empty()
            && self.internal.pending_jump_id.is_empty()
            && !self.internal.preserve_toast_on_reload
            && s.status_hint == self.status_toast
            && digest_content_eq(&self.items, &s.items)
    }

    pub(crate) fn apply_search_snapshot(&mut self, snap: crate::runtime_bridge::SearchSnapshot) {
        if snap.stale {
            return;
        }
        if Self::is_superseded_generation(snap.generation) {
            self.internal.summon_jump_armed = false;
            if self.internal.jump_nav {
                self.internal.jump_nav = false;
                self.internal.pending_jump_id.clear();
            }
            if self.query.is_empty() {
                self.searching = false;
            }
            return;
        }
        let display_query =
            if snap.query == self.internal.engine_query && !self.internal.clean_query.is_empty() {
                self.internal.clean_query.clone()
            } else {
                self.internal.clean_query = snap.query.clone();
                self.internal.engine_query = snap.query.clone();
                snap.query.clone()
            };
        let previous_jump = self.current_jump_entry();
        let previous_query = self.query.clone();
        let (previous_len, previous_digest) = digest_display_ids(&self.items);
        let prev_id = self
            .items
            .get_mut(self.selected_index)
            .map(|item| std::mem::take(&mut item.id));
        let chrome = TriggerChrome {
            kind: &snap.trigger_kind,
            label: &snap.trigger_label,
            keyword: &snap.trigger_keyword,
            placeholder: &snap.trigger_placeholder,
            icon_key: &snap.trigger_icon_key,
            tone: &snap.trigger_tone,
        };
        self.apply_resolved_chrome(&display_query, chrome);
        self.items = map_items(snap.items);
        self.searching = false;
        let preserved = prev_id
            .as_deref()
            .filter(|id| !id.is_empty())
            .and_then(|id| self.items.iter().position(|item| item.id == id));
        let pending_sel = if self.internal.pending_select_path.is_empty() {
            None
        } else {
            Some(std::mem::take(&mut self.internal.pending_select_path))
        };
        let pinned = Self::matched_select_index(&pending_sel.or(snap.select_path), &self.items);
        self.selected_index = pinned.or(preserved).unwrap_or(0);
        if !self.internal.pending_jump_id.is_empty() {
            let id = std::mem::take(&mut self.internal.pending_jump_id);
            if let Some(index) = self.items.iter().position(|item| item.id == id) {
                self.selected_index = index;
            }
        }
        if !std::mem::take(&mut self.internal.preserve_toast_on_reload) {
            self.status_toast = snap.status_hint;
        }
        self.buffer_count = snap.buffer_count;
        self.sync_selection();
        let (next_len, next_digest) = digest_display_ids(&self.items);
        if (previous_len != next_len || previous_digest != next_digest || pinned.is_some())
            && !self.items.is_empty()
            && let Some(h) = crate::runtime_bridge::current_app_handle()
        {
            let lbl = draki_runtime::PRIMARY_WINDOW_LABEL;
            let _ = h.scroll_to_item(lbl, "spark-results", self.selected_index);
        }
        self.sync_post_search_preview();
        self.sync_nav_flags();
        if self.internal.summon_jump_armed {
            self.internal.summon_jump_armed = false;
            if !self.internal.jump_nav
                && (self.query != previous_query || self.current_jump_entry() != previous_jump)
            {
                self.push_past_location(previous_jump);
            }
        }
        self.internal.jump_nav = false;
        self.capture_visible_origin();
        self.reconcile_surface();
    }
}

#[cfg(test)]
mod search_hotpath_tests {
    use super::super::tests_support::{footer_item, footer_snapshot, poll_search};
    use super::*;
    use crate::runtime_bridge as rb;

    #[test]
    fn commit_query_paints_tier1_without_searching_flash_and_stale_short_circuits() {
        let _guard = rb::launcher_test_guard();
        let _runtime = rb::install();
        let mut state = State::default();
        let fut = state.set_query("=2+2".to_string());
        assert!(!state.searching && state.items.first().map(|i| i.kind.as_str()) == Some("calc"));
        assert!(!poll_search(fut).stale);

        state.selected_path = "/tmp/keep.rs".to_string();
        state.selected_can_preview = true;
        state.status_toast = "Keep toast".to_string();
        state.trigger_kind = "files".to_string();
        let mut stale = rb::SearchSnapshot::stale();
        stale.trigger_kind = "google".to_string();
        stale.status_hint = "Mutated".to_string();
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let preview = rt.block_on(state.do_apply_search_results(stale));
        assert!(preview.stale && !state.preview_open && !state.preview_loading);
        assert_eq!(
            (state.trigger_kind.as_str(), state.status_toast.as_str()),
            ("files", "Keep toast")
        );

        let a = footer_item(
            "id-a",
            "app",
            "open_path",
            "/Applications/A.app",
            true,
            true,
            "",
        );
        let b = footer_item(
            "id-b",
            "app",
            "open_path",
            "/Applications/B.app",
            true,
            true,
            "",
        );
        let c = footer_item(
            "id-c",
            "app",
            "open_path",
            "/Applications/C.app",
            true,
            true,
            "",
        );
        state.apply_search_snapshot(footer_snapshot(vec![a.clone(), b.clone()]));
        state.selected_index = 1;
        state.sync_selection();
        state.apply_search_snapshot(footer_snapshot(vec![c, b, a]));
        assert_eq!(
            (state.selected_index, state.items[1].id.as_str()),
            (1, "id-b")
        );
    }
}
