use std::sync::Arc;
use std::time::Duration;

use spark_core::{
    ItemAction, ItemControl, QueryResponse, SearchItem, SummonContext, detect_summon_context,
};

use super::browse::sync_active_browse_context;
use super::buffer::{buffer_result_items, parse_buffer_query, vscode_available};
use super::launcher::install;
use super::mapping::{
    action_type, map_hotkey_card, map_secondary_actions, should_resolve_item_icon,
};
use super::marks::{list_marks, marks_result_items, parse_marks_query};
use super::runtime::SparkRuntime;
use super::search_debounce::{DebouncePermit, tier2_debounce_delay_for_query};
use super::triggers::{TriggerPresentation, lock_mutex, resolve_trigger, trigger_from_badge};
use super::types::{
    BootstrapFuture, BootstrapSnapshot, ControlChoiceSnapshot, PluginHotkeyCard, SEARCH_LIMIT,
    SearchFuture, SearchSnapshot, SnapshotItem,
};
use super::{commit_after_debounce, debounce_delay_for_query, supersede_debounce};

pub fn search_async(query: String) -> SearchFuture {
    let rt = install();
    let (generation, permit) = rt.next_search_permit();
    let delay = debounce_delay_for_query(&query, &rt.engine.cached_plugin_triggers());
    rt.spawn_debounced_search(generation, query, delay, permit)
}

pub fn stale_search() -> SearchFuture {
    Box::pin(async { SearchSnapshot::stale() })
}

pub fn is_latest_search_generation(generation: u64) -> bool {
    install().is_latest_generation(generation)
}

pub fn bootstrap_async() -> BootstrapFuture {
    let runtime = install();
    let generation = runtime.begin_search();
    Box::pin(async move {
        let task_rt = Arc::clone(&runtime);
        runtime
            .tokio
            .spawn(async move {
                let hk = task_rt.hotkey_view();
                *lock_mutex(&task_rt.summon_ctx) = detect_summon_context().await;
                BootstrapSnapshot {
                    active_hotkey: hk.active_hotkey,
                    spotlight_conflict: hk.spotlight_conflict,
                    spotlight_disabled_by_spark: hk.spotlight_disabled_by_spark,
                    hotkey_guidance: hk.hotkey_guidance,
                    show_onboarding: hk.show_onboarding,
                    search: task_rt.search_snapshot(generation, "").await,
                }
            })
            .await
            .unwrap_or_else(|_| BootstrapSnapshot {
                active_hotkey: "Alt+Space".into(),
                spotlight_conflict: false,
                spotlight_disabled_by_spark: false,
                hotkey_guidance: String::new(),
                show_onboarding: false,
                search: SearchSnapshot::stale(),
            })
    })
}

fn map_control_ref(c: Option<&ItemControl>) -> (String, bool, String, Vec<ControlChoiceSnapshot>) {
    match c {
        Some(ItemControl::Toggle { checked, .. }) => ("toggle".into(), *checked, "".into(), vec![]),
        Some(ItemControl::Choices { selected, options }) => (
            "choices".into(),
            false,
            selected.clone(),
            options
                .iter()
                .map(|o| ControlChoiceSnapshot {
                    value: o.value.clone(),
                    label: o.label.clone(),
                })
                .collect(),
        ),
        None => ("".into(), false, "".into(), vec![]),
    }
}

pub(in crate::runtime_bridge) fn map_item_ref(item: &SearchItem) -> SnapshotItem {
    let kind = item.kind.as_str().to_string();
    let icon_key = if item.icon_key.is_empty() {
        kind.clone()
    } else {
        item.icon_key.clone()
    };
    let path = item.path.clone().unwrap_or_default();
    let icon_path = if should_resolve_item_icon(&kind, &path) {
        crate::app_icons::cached_app_icon(&path)
    } else {
        String::new()
    };
    let has = |pred: fn(&ItemAction) -> bool| {
        pred(&item.primary_action) || item.secondary_actions.iter().any(|a| pred(&a.action))
    };
    let (control_kind, control_checked, control_value, control_options) =
        map_control_ref(item.control.as_ref());
    SnapshotItem {
        id: item.id.clone(),
        title: item.title.clone(),
        subtitle: item.subtitle.clone(),
        kind,
        icon_key,
        icon_path,
        badge: item.badge.clone().unwrap_or_default(),
        path,
        preview_text: item.preview_text.clone().unwrap_or_default(),
        autocomplete: item.autocomplete.clone().unwrap_or_default(),
        primary_action: action_type(&item.primary_action).to_string(),
        can_reveal: has(|a| matches!(a, ItemAction::RevealInFinder { .. })),
        can_copy_path: has(|a| matches!(a, ItemAction::CopyPath { .. })),
        secondary_actions: map_secondary_actions(&item.secondary_actions),
        control_kind,
        control_checked,
        control_value,
        control_options,
    }
}

impl SparkRuntime {
    fn next_search_permit(&self) -> (u64, DebouncePermit) {
        let generation = self.begin_search();
        let permit = supersede_debounce(
            &self.search_debounce_cancel,
            &self.scope.token(),
            generation,
        );
        self.engine.cancel_active_search();
        (generation, permit)
    }

    pub(crate) fn search_tiered(
        self: &Arc<Self>,
        query: String,
    ) -> (Option<SearchSnapshot>, Option<SearchFuture>) {
        let (generation, permit) = self.next_search_permit();
        if parse_buffer_query(&query).is_some() {
            return (Some(self.finish_buffer_search(generation, &query)), None);
        }
        if parse_marks_query(&query).is_some() {
            return (Some(self.finish_marks_search(generation, &query)), None);
        }
        let ctx = self.current_summon_ctx();
        let instant = self
            .engine
            .search_instant_local(&query, SEARCH_LIMIT, &ctx)
            .map(|resp| self.finish_search(generation, &query, resp));
        if !self.engine.needs_async_tier2(&query, SEARCH_LIMIT) {
            return (instant, None);
        }
        let delay = tier2_debounce_delay_for_query(
            &query,
            &self.engine.cached_plugin_triggers(),
            instant.is_some(),
        );
        (
            instant,
            Some(self.spawn_debounced_search(generation, query, delay, permit)),
        )
    }

    fn spawn_debounced_search(
        self: &Arc<Self>,
        generation: u64,
        query: String,
        delay: Duration,
        permit: DebouncePermit,
    ) -> SearchFuture {
        let runtime = Arc::clone(self);
        let cancel = super::debounce_cancel_token(&permit);
        Box::pin(async move {
            let task_rt = Arc::clone(&runtime);
            runtime
                .tokio
                .spawn(async move {
                    let latest_rt = Arc::clone(&task_rt);
                    commit_after_debounce(
                        delay,
                        permit,
                        move || latest_rt.current_generation(),
                        move || async move {
                            if cancel.is_cancelled() || !task_rt.is_latest_generation(generation) {
                                return SearchSnapshot::stale();
                            }
                            let snap = task_rt.search_snapshot(generation, &query).await;
                            if cancel.is_cancelled() || !task_rt.is_latest_generation(generation) {
                                SearchSnapshot::stale()
                            } else {
                                snap
                            }
                        },
                    )
                    .await
                    .unwrap_or_else(SearchSnapshot::stale)
                })
                .await
                .unwrap_or_else(|_| SearchSnapshot::stale())
        })
    }

    pub(in crate::runtime_bridge) fn current_summon_ctx(&self) -> SummonContext {
        lock_mutex(&self.summon_ctx).clone()
    }
    pub(in crate::runtime_bridge) fn plugin_hotkey_cards(&self) -> Vec<PluginHotkeyCard> {
        lock_mutex(&self.plugin_hotkeys)
            .bindings()
            .iter()
            .map(map_hotkey_card)
            .collect()
    }
    pub(in crate::runtime_bridge) fn begin_search(&self) -> u64 {
        let mut latest = lock_mutex(&self.latest);
        latest.generation = latest.generation.saturating_add(1);
        latest.generation
    }
    pub(in crate::runtime_bridge) fn current_generation(&self) -> u64 {
        lock_mutex(&self.latest).generation
    }
    pub(in crate::runtime_bridge) fn is_latest_generation(&self, generation: u64) -> bool {
        self.current_generation() == generation
    }
    pub(in crate::runtime_bridge) async fn search_snapshot(
        &self,
        generation: u64,
        query: &str,
    ) -> SearchSnapshot {
        self.search_snapshot_with(generation, query, self.current_summon_ctx())
            .await
    }

    pub(in crate::runtime_bridge) async fn search_snapshot_with(
        &self,
        generation: u64,
        query: &str,
        ctx: SummonContext,
    ) -> SearchSnapshot {
        if !self.is_latest_generation(generation) {
            return SearchSnapshot::stale();
        }
        if parse_buffer_query(query).is_some() {
            return self.finish_buffer_search(generation, query);
        }
        if parse_marks_query(query).is_some() {
            return self.finish_marks_search(generation, query);
        }
        sync_active_browse_context(&self.hub, query);
        let resp = self
            .engine
            .search_with_context(query, SEARCH_LIMIT, &ctx)
            .await;
        if !self.is_latest_generation(generation) {
            return SearchSnapshot::stale();
        }
        self.finish_search(generation, query, resp)
    }

    fn commit_snapshot(
        &self,
        generation: u64,
        query: &str,
        t: TriggerPresentation,
        items: Vec<SearchItem>,
        status_hint: String,
        buffer_count: usize,
    ) -> SearchSnapshot {
        if !self.is_latest_generation(generation) {
            return SearchSnapshot::stale();
        }
        let mapped: Vec<SnapshotItem> = items.iter().map(map_item_ref).collect();
        let mut latest = lock_mutex(&self.latest);
        if latest.generation != generation {
            return SearchSnapshot::stale();
        }
        latest.query = query.to_string();
        latest.items = items;
        drop(latest);
        SearchSnapshot {
            stale: false,
            generation,
            query: query.to_string(),
            trigger_kind: t.kind,
            trigger_label: t.label,
            trigger_keyword: t.keyword,
            trigger_placeholder: t.placeholder,
            trigger_icon_key: t.icon_key,
            trigger_tone: t.tone,
            items: mapped,
            status_hint,
            select_path: None,
            buffer_count,
        }
    }

    pub(in crate::runtime_bridge) fn finish_buffer_search(
        &self,
        generation: u64,
        query: &str,
    ) -> SearchSnapshot {
        let Some(parsed) = parse_buffer_query(query) else {
            return SearchSnapshot::stale();
        };
        let (items, count) = {
            let buffer = lock_mutex(&self.file_buffer);
            (
                buffer_result_items(&buffer, parsed.filter, vscode_available()),
                buffer.len(),
            )
        };
        let mut trigger = resolve_trigger(query, &[]);
        trigger.keyword = parsed.keyword.to_string();
        let hint = if count == 0 {
            "File buffer is empty".into()
        } else {
            format!("{count} buffered")
        };
        self.commit_snapshot(generation, query, trigger, items, hint, count)
    }

    pub(in crate::runtime_bridge) fn finish_marks_search(
        &self,
        generation: u64,
        query: &str,
    ) -> SearchSnapshot {
        let Some(parsed) = parse_marks_query(query) else {
            return SearchSnapshot::stale();
        };
        let marks = list_marks();
        let count = marks.len();
        let items = marks_result_items(&marks, parsed.filter);
        let buffer_count = lock_mutex(&self.file_buffer).len();
        let mut trigger = resolve_trigger(query, &[]);
        trigger.keyword = parsed.keyword.to_string();
        let hint = if count == 0 {
            "No marks pinned yet".into()
        } else {
            format!("{count} marks")
        };
        self.commit_snapshot(generation, query, trigger, items, hint, buffer_count)
    }

    pub(in crate::runtime_bridge) fn finish_search(
        &self,
        generation: u64,
        query: &str,
        resp: QueryResponse,
    ) -> SearchSnapshot {
        let resp = super::notes_host::augment_notes_response(query, resp);
        let buffer_count = lock_mutex(&self.file_buffer).len();
        let web_on = self.engine.is_core_plugin_enabled("web-search");
        let trigger = trigger_from_badge(query, resp.trigger_badge.as_ref(), web_on);
        self.commit_snapshot(
            generation,
            query,
            trigger,
            resp.items,
            resp.status_hint,
            buffer_count,
        )
    }
}
