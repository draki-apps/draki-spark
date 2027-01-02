use super::super::State;
use super::triggers::{collapsed_argument, join_keyword, query_chrome, strip_keyword};
use super::types::TriggerChrome;

impl State {
    pub(crate) fn do_init_runtime(&mut self) -> crate::runtime_bridge::BootstrapFuture {
        self.searching = true;
        crate::runtime_bridge::bootstrap_async()
    }
    pub(crate) fn do_apply_bootstrap(&mut self, snap: crate::runtime_bridge::BootstrapSnapshot) {
        self.active_hotkey = snap.active_hotkey;
        self.spotlight_conflict = snap.spotlight_conflict;
        self.spotlight_disabled_by_spark = snap.spotlight_disabled_by_spark;
        self.hotkey_guidance = snap.hotkey_guidance;
        self.show_onboarding = snap.show_onboarding;
        self.vim_mode = crate::runtime_bridge::load_vim_mode();
        let _ = crate::runtime_bridge::load_query_history_enabled();
        self.effective_locale = crate::runtime_bridge::effective_locale();
        self.refresh_mark_chips();
        crate::runtime_bridge::apply_saved_theme();
        self.apply_search_snapshot(snap.search);
    }
    #[cfg(test)]
    pub(crate) fn open_clipboard(&mut self) -> crate::runtime_bridge::SearchFuture {
        self.do_open_clipboard()
    }
    pub(crate) fn do_open_clipboard(&mut self) -> crate::runtime_bridge::SearchFuture {
        self.do_enter_insert();
        self.show_onboarding = false;
        self.clear_preview();
        self.set_query("cb ".to_string())
    }
    pub(crate) fn do_refresh_summon(&mut self) -> crate::runtime_bridge::SearchFuture {
        let explicit = crate::runtime_bridge::pending_summon_is_explicit();
        if !self.prepare_summon(explicit) {
            crate::runtime_bridge::discard_pending_summon();
            return crate::runtime_bridge::stale_search();
        }
        self.searching = true;
        crate::runtime_bridge::take_pending_summon_async()
    }
    pub(crate) fn prepare_summon(&mut self, explicit: bool) -> bool {
        self.close_history_overlay_discard();
        self.internal.history_nav.reset();
        self.cancel_mark_mode();
        self.refresh_mark_chips();
        self.vim_normal = false;
        self.show_cheatsheet = false;
        self.close_snippet_fill();
        if self.show_onboarding && !explicit {
            self.internal.summon_jump_armed = false;
            return false;
        }
        if explicit {
            self.show_onboarding = false;
        }
        self.internal.summon_jump_armed = true;
        true
    }
    pub(crate) fn do_set_query(&mut self, next: String) -> crate::runtime_bridge::SearchFuture {
        if next.is_empty() || next == "buf " {
            self.do_enter_insert();
        }
        if self.vim_normal {
            return crate::runtime_bridge::stale_search();
        }
        self.internal.keyword_expanded = false;
        self.commit_query(next)
    }
    pub(crate) fn do_set_query_input(
        &mut self,
        vis: String,
    ) -> crate::runtime_bridge::SearchFuture {
        if self.vim_normal {
            return crate::runtime_bridge::stale_search();
        }
        let kw = &self.internal.trigger_keyword;
        let canonical = if !self.internal.keyword_expanded
            && collapsed_argument(&self.query, &self.trigger_kind, kw).is_some()
        {
            join_keyword(kw, &vis)
        } else {
            vis
        };
        self.internal.keyword_expanded = false;
        self.commit_query(canonical)
    }
    pub(crate) fn do_leave_trigger(
        &mut self,
        clear_all: bool,
    ) -> crate::runtime_bridge::SearchFuture {
        if clear_all {
            self.do_enter_insert();
            self.do_clear_trigger()
        } else {
            self.do_exit_trigger()
        }
    }
    pub(crate) fn do_exit_trigger(&mut self) -> crate::runtime_bridge::SearchFuture {
        if self.query_input.is_empty()
            && !self.internal.trigger_keyword.is_empty()
            && !matches!(self.internal.trigger_keyword.as_str(), "/" | "~" | "'")
            && self.trigger_kind != "none"
        {
            let restored = format!("{} ", self.internal.trigger_keyword);
            self.internal.keyword_expanded = true;
            self.clear_preview();
            return self.commit_query(restored);
        }
        crate::runtime_bridge::stale_search()
    }
    pub(crate) fn commit_query(&mut self, next: String) -> crate::runtime_bridge::SearchFuture {
        self.internal.history_nav.reset();
        self.commit_query_preserving_history_nav(next)
    }
    pub(crate) fn commit_query_preserving_history_nav(
        &mut self,
        next: String,
    ) -> crate::runtime_bridge::SearchFuture {
        self.mark_mode.clear();
        self.internal.marks_restore = None;
        let next = self.prepare_committed_query(next);
        let mut r: crate::runtime_bridge::TriggerPresentation =
            crate::runtime_bridge::lookup_trigger_meta(&next);
        if r.kind == "none"
            && collapsed_argument(&next, &self.trigger_kind, &self.internal.trigger_keyword)
                .is_some()
        {
            r.kind = self.trigger_kind.clone();
            r.label = self.trigger_label.clone();
            r.keyword = self.internal.trigger_keyword.clone();
            r.placeholder = self.trigger_placeholder.clone();
            r.icon_key = self.trigger_icon_key.clone();
            r.tone = self.trigger_tone.clone();
        }
        let same_trigger = r.kind == self.trigger_kind && r.kind != "none";
        if r.kind != self.trigger_kind {
            self.remember_current();
        }
        let chrome = TriggerChrome {
            kind: &r.kind,
            label: &r.label,
            keyword: &r.keyword,
            placeholder: &r.placeholder,
            icon_key: &r.icon_key,
            tone: &r.tone,
        };
        self.apply_resolved_chrome(&next, chrome);
        if !matches!(self.trigger_kind.as_str(), "files" | "live-grep") && !same_trigger {
            self.preview_open = false;
        }
        self.sync_nav_flags();
        self.reconcile_surface();
        let engine = self.compose_engine_query();
        self.internal.clean_query = self.query.clone();
        self.internal.engine_query = engine.clone();
        self.internal.preserve_toast_on_reload = false;
        self.status_toast.clear();
        let (instant, tier2) = crate::runtime_bridge::install().search_tiered(engine);
        if let Some(snapshot) = instant {
            if let Some(future) = tier2 {
                self.apply_search_snapshot(snapshot);
                return future;
            }
            let ready = snapshot.clone();
            self.apply_search_snapshot(snapshot);
            return Box::pin(std::future::ready(ready));
        }
        self.searching = tier2.is_some();
        tier2.unwrap_or_else(crate::runtime_bridge::stale_search)
    }
    pub(crate) fn apply_resolved_chrome(&mut self, raw: &str, t: TriggerChrome<'_>) {
        let kw_exp = self.internal.keyword_expanded;
        let c = query_chrome(raw, t.kind, t.label, t.keyword, t.placeholder, kw_exp);
        self.query = raw.to_string();
        self.query_input = c.input;
        self.trigger_kind = c.kind;
        self.trigger_label = c.label;
        self.internal.trigger_keyword = c.keyword;
        self.trigger_placeholder = c.placeholder;
        if self.trigger_kind == "none" {
            self.trigger_icon_key.clear();
            self.trigger_tone.clear();
        } else {
            self.trigger_icon_key = t.icon_key.to_string();
            self.trigger_tone = t.tone.to_string();
        }
        self.refresh_ghost_suggestion();
    }
    pub(crate) fn do_apply_search_results(
        &mut self,
        snapshot: crate::runtime_bridge::SearchSnapshot,
    ) -> crate::runtime_bridge::PreviewFuture {
        if snapshot.stale {
            return crate::runtime_bridge::stale_preview();
        }
        if Self::is_superseded_generation(snapshot.generation) {
            self.apply_search_snapshot(snapshot);
            return crate::runtime_bridge::stale_preview();
        }
        if !self.is_already_painted_tier1(&snapshot) {
            self.apply_search_snapshot(snapshot);
        }
        self.maybe_load_selected_preview(false)
    }
    pub(crate) fn do_clear_trigger(&mut self) -> crate::runtime_bridge::SearchFuture {
        self.do_enter_insert();
        if self.trigger_kind == "none" {
            return crate::runtime_bridge::stale_search();
        }
        self.clear_preview();
        let clear_root = (self.trigger_kind == "files"
            && matches!(self.internal.trigger_keyword.as_str(), "" | "/" | "~"))
            || (self.trigger_kind == "marks" && self.internal.trigger_keyword == "'");
        self.internal.keyword_expanded = false;
        if clear_root {
            return self.commit_query(String::new());
        }
        self.commit_query(strip_keyword(&self.query, &self.internal.trigger_keyword))
    }
    pub(crate) fn do_reload_host_config(&mut self) -> crate::runtime_bridge::SearchFuture {
        self.vim_mode = crate::runtime_bridge::load_vim_mode();
        if !self.vim_mode {
            self.vim_normal = false;
            self.show_cheatsheet = false;
        }
        self.effective_locale = crate::runtime_bridge::effective_locale();
        let _ = crate::runtime_bridge::load_query_history_enabled();
        self.refresh_mark_chips();
        self.refresh_ghost_suggestion();
        if self.show_history_overlay {
            self.rebuild_history_overlay();
        }
        if !self.mark_mode.is_empty() || !crate::runtime_bridge::launcher_is_visible() {
            return crate::runtime_bridge::stale_search();
        }
        self.internal.preserve_toast_on_reload = !self.status_toast.is_empty();
        self.searching = true;
        crate::runtime_bridge::search_async(self.compose_engine_query())
    }
    pub(crate) fn do_apply_locale(&mut self, payload: String) {
        let t = payload.trim();
        self.effective_locale = if matches!(t, "en" | "zh-CN") {
            t.to_string()
        } else {
            crate::runtime_bridge::effective_locale()
        };
        self.internal.preserve_toast_on_reload = false;
        self.status_toast.clear();
    }
}
