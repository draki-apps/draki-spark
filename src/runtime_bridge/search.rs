#![allow(unused_imports)]
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use anyhow::Context;
use draki_plugin_clipboard::{ClipboardPlugin, DummyClipboardListener, SystemClipboard};
use draki_plugin_opener::OpenerPlugin;
use draki_runtime::{AppHandle, WindowCommand};
use spark_core::file_buffer::{self, BufferToggle, FileBuffer};
use spark_core::system::execute_system_command;
use spark_core::{
    ActiveContext, AsyncPluginProvider, ClipboardStore, ContextProviderRegistry, FilePreview,
    FrontmostAppRef, HotkeySetupManager, ItemAction, ItemControl, ItemKind, PluginActionOutcome,
    PluginHotkeyBinding, PluginHotkeyStore, QueryResponse, SearchItem, SparkEngine,
    SpotlightConflictStatus, SummonContext, TaskScope, TriggerBadge, detect_summon_context,
    preview_path_page_async,
};
use spark_plugin_host::WasmPluginHost;
use tokio_util::sync::CancellationToken;

use crate::plugin_hub::PluginHub;

use super::activate::*;
use super::browse::*;
use super::buffer::*;
use super::catalog::*;
use super::clipboard::*;
use super::launcher::*;
use super::mapping::*;
use super::marks::*;
use super::pasteboard::*;
use super::plugin_actions::*;
use super::preview::*;
use super::runtime::*;
use super::summon::*;
use super::triggers::*;
use super::types::*;
use super::{commit_after_debounce, debounce_delay_for_query, supersede_debounce};

/// Debounced search for typed input.
///
/// Empty text and a bare trigger run immediately. Every other query waits for the base
/// input delay or the plugin manifest `debounce_ms`, whichever is higher. A newer call
/// cancels the pending wait and any search already running in the engine.
pub fn search_async(query: String) -> SearchFuture {
    let runtime = install();
    let generation = runtime.begin_search();
    let permit = supersede_debounce(
        &runtime.search_debounce_cancel,
        &runtime.scope.token(),
        generation,
    );
    runtime.engine.cancel_active_search();
    let triggers = runtime.engine.cached_plugin_triggers();
    let delay = debounce_delay_for_query(&query, &triggers);
    let cancel = super::debounce_cancel_token(&permit);
    Box::pin(async move {
        let task_runtime = Arc::clone(&runtime);
        let joined = runtime.tokio.spawn(async move {
            let latest_runtime = Arc::clone(&task_runtime);
            let search_runtime = Arc::clone(&task_runtime);
            let snapshot = commit_after_debounce(
                delay,
                permit,
                move || latest_runtime.current_generation(),
                move || async move {
                    let _flight = search_runtime.search_flight.lock().await;
                    if cancel.is_cancelled() || !search_runtime.is_latest_generation(generation) {
                        return SearchSnapshot::stale();
                    }
                    let snapshot = search_runtime.search_snapshot(generation, &query).await;
                    if cancel.is_cancelled() || !search_runtime.is_latest_generation(generation) {
                        return SearchSnapshot::stale();
                    }
                    snapshot
                },
            )
            .await;
            snapshot.unwrap_or_else(SearchSnapshot::stale)
        });
        joined.await.unwrap_or_else(|_| SearchSnapshot::stale())
    })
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
        let task_runtime = Arc::clone(&runtime);
        let joined = runtime.tokio.spawn(async move {
            let hotkey = task_runtime.hotkey_view();
            let ctx = detect_summon_context().await;
            *lock_mutex(&task_runtime.summon_ctx) = ctx;
            let search = task_runtime.search_snapshot(generation, "").await;
            BootstrapSnapshot {
                active_hotkey: hotkey.active_hotkey,
                spotlight_conflict: hotkey.spotlight_conflict,
                spotlight_disabled_by_spark: hotkey.spotlight_disabled_by_spark,
                hotkey_guidance: hotkey.hotkey_guidance,
                show_onboarding: hotkey.show_onboarding,
                search,
            }
        });
        joined.await.unwrap_or_else(|_| BootstrapSnapshot {
            active_hotkey: "Alt+Space".to_string(),
            spotlight_conflict: false,
            spotlight_disabled_by_spark: false,
            hotkey_guidance: String::new(),
            show_onboarding: false,
            search: SearchSnapshot::stale(),
        })
    })
}
impl SparkRuntime {
    pub(in crate::runtime_bridge) fn current_summon_ctx(&self) -> SummonContext {
        lock_mutex(&self.summon_ctx).clone()
    }
}
impl SparkRuntime {
    pub(in crate::runtime_bridge) fn plugin_hotkey_cards(&self) -> Vec<PluginHotkeyCard> {
        lock_mutex(&self.plugin_hotkeys)
            .bindings()
            .iter()
            .map(map_hotkey_card)
            .collect()
    }
}
impl SparkRuntime {
    pub(in crate::runtime_bridge) fn begin_search(&self) -> u64 {
        let mut latest = lock_mutex(&self.latest);
        latest.generation = latest.generation.saturating_add(1);
        latest.generation
    }
}
impl SparkRuntime {
    pub(in crate::runtime_bridge) fn current_generation(&self) -> u64 {
        lock_mutex(&self.latest).generation
    }
}
impl SparkRuntime {
    pub(in crate::runtime_bridge) fn is_latest_generation(&self, generation: u64) -> bool {
        self.current_generation() == generation
    }
}
impl SparkRuntime {
    pub(in crate::runtime_bridge) async fn search_snapshot(
        &self,
        generation: u64,
        query: &str,
    ) -> SearchSnapshot {
        self.search_snapshot_with(generation, query, self.current_summon_ctx())
            .await
    }
}
impl SparkRuntime {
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
        let response = self
            .engine
            .search_with_context(query, SEARCH_LIMIT, &ctx)
            .await;
        if !self.is_latest_generation(generation) {
            return SearchSnapshot::stale();
        }
        self.finish_search(generation, query, response)
    }
}
impl SparkRuntime {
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
            let items = buffer_result_items(&buffer, parsed.filter, vscode_available());
            (items, buffer.len())
        };
        {
            let mut latest = lock_mutex(&self.latest);
            if latest.generation != generation {
                return SearchSnapshot::stale();
            }
            latest.query = query.to_string();
            latest.items = items.clone();
        }
        let mut trigger = resolve_trigger(query, &[]);
        trigger.keyword = parsed.keyword.to_string();
        SearchSnapshot {
            stale: false,
            generation,
            query: query.to_string(),
            trigger_kind: trigger.kind,
            trigger_label: trigger.label,
            trigger_keyword: trigger.keyword,
            trigger_placeholder: trigger.placeholder,
            trigger_icon_key: trigger.icon_key,
            trigger_tone: trigger.tone,
            items: items.into_iter().map(map_item).collect(),
            status_hint: if count == 0 {
                "File buffer is empty".to_string()
            } else {
                format!("{count} buffered")
            },
            select_path: None,
            buffer_count: count,
        }
    }
}
impl SparkRuntime {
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
        {
            let mut latest = lock_mutex(&self.latest);
            if latest.generation != generation {
                return SearchSnapshot::stale();
            }
            latest.query = query.to_string();
            latest.items = items.clone();
        }
        let mut trigger = resolve_trigger(query, &[]);
        trigger.keyword = parsed.keyword.to_string();
        SearchSnapshot {
            stale: false,
            generation,
            query: query.to_string(),
            trigger_kind: trigger.kind,
            trigger_label: trigger.label,
            trigger_keyword: trigger.keyword,
            trigger_placeholder: trigger.placeholder,
            trigger_icon_key: trigger.icon_key,
            trigger_tone: trigger.tone,
            items: items.into_iter().map(map_item).collect(),
            status_hint: if count == 0 {
                "No marks pinned yet".to_string()
            } else {
                format!("{count} marks")
            },
            select_path: None,
            buffer_count,
        }
    }
}
impl SparkRuntime {
    pub(in crate::runtime_bridge) fn finish_search(
        &self,
        generation: u64,
        query: &str,
        response: QueryResponse,
    ) -> SearchSnapshot {
        let buffer_count = lock_mutex(&self.file_buffer).len();
        {
            let mut latest = lock_mutex(&self.latest);
            if latest.generation != generation {
                return SearchSnapshot::stale();
            }
            latest.query = query.to_string();
            latest.items = response.items.clone();
        }

        let trigger = trigger_from_badge(
            query,
            response.trigger_badge.as_ref(),
            self.engine.is_core_plugin_enabled("web-search"),
        );
        SearchSnapshot {
            stale: false,
            generation,
            query: query.to_string(),
            trigger_kind: trigger.kind,
            trigger_label: trigger.label,
            trigger_keyword: trigger.keyword,
            trigger_placeholder: trigger.placeholder,
            trigger_icon_key: trigger.icon_key,
            trigger_tone: trigger.tone,
            items: response.items.into_iter().map(map_item).collect(),
            status_hint: response.status_hint,
            select_path: None,
            buffer_count,
        }
    }
}
