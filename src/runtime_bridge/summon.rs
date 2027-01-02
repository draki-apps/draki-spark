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
use super::pasteboard::*;
use super::plugin_actions::*;
use super::preview::*;
use super::runtime::*;
use super::search::*;
use super::triggers::*;
use super::types::*;
use super::{commit_after_debounce, debounce_delay_for_query, supersede_debounce};

pub(in crate::runtime_bridge) enum PendingSummon {
    Trigger(String),
    Context(tokio::task::JoinHandle<SummonContext>),
    ActiveContext(tokio::task::JoinHandle<Option<ActiveContext>>),
    Empty,
}
pub(in crate::runtime_bridge) struct PendingBrowserProbe {
    epoch: u64,
    bundle_id: Option<String>,
    cancel: CancellationToken,
    handle: tokio::task::JoinHandle<Option<spark_cap_browser::ActiveBrowserTab>>,
}
impl PendingBrowserProbe {
    pub(in crate::runtime_bridge) fn abort(self) {
        self.cancel.cancel();
        self.handle.abort();
    }
}
pub(in crate::runtime_bridge) struct ResolvedBrowserProbe {
    epoch: u64,
    bundle_id: Option<String>,
    tab: Option<spark_cap_browser::ActiveBrowserTab>,
}
pub(in crate::runtime_bridge) struct BrowserSummonTarget {
    bundle_id: Option<String>,
    app_name: Option<String>,
}
impl PendingSummon {
    pub(in crate::runtime_bridge) fn abort(self) {
        match self {
            Self::Context(handle) => handle.abort(),
            Self::ActiveContext(handle) => handle.abort(),
            Self::Trigger(_) | Self::Empty => {}
        }
    }
}
pub(in crate::runtime_bridge) enum ResolvedSummon {
    Trigger(String),
    Context(SummonContext),
    Active(ActiveContext),
    Empty,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::runtime_bridge) enum PlainSummonPlan {
    ActiveContext,
    Context,
    Empty,
}
pub(in crate::runtime_bridge) struct ActiveNavigation {
    pub(in crate::runtime_bridge) directory: Option<PathBuf>,
    pub(in crate::runtime_bridge) selected_files: Vec<PathBuf>,
    pub(in crate::runtime_bridge) query: String,
    pub(in crate::runtime_bridge) select_path: Option<String>,
}
pub(in crate::runtime_bridge) fn active_context_navigation(
    ctx: &ActiveContext,
) -> ActiveNavigation {
    let directory = ctx.effective_dir();
    let select_path = ctx
        .primary_selected()
        .map(|path| path.to_string_lossy().into_owned());
    let query = directory
        .as_deref()
        .map(directory_browse_query)
        .unwrap_or_default();
    ActiveNavigation {
        directory,
        selected_files: ctx.selected_files.clone(),
        query,
        select_path,
    }
}
/// Plugins that claim `app` through `[provides.context_provider]` count as a match even when no
/// built-in provider does, so new tools never need a hardcoded rule in core.
pub(in crate::runtime_bridge) fn plan_plain_summon(
    app: &FrontmostAppRef,
    files_enabled: bool,
    plugin_claims_context: bool,
) -> PlainSummonPlan {
    let registry = ContextProviderRegistry::with_defaults();
    let matched = plugin_claims_context
        || registry.matching_provider_id(app).is_some()
        || crate::window_focus::is_finder_frontmost(app.bundle_id.as_deref(), app.name.as_deref());
    if matched && files_enabled {
        PlainSummonPlan::ActiveContext
    } else if matched {
        PlainSummonPlan::Empty
    } else {
        PlainSummonPlan::Context
    }
}
/// Spark's own process is already removed by [`crate::window_focus::external_frontmost_app`].
/// A missing external app keeps `pid` unset instead of adopting Spark's pid.
pub(in crate::runtime_bridge) fn frontmost_app_ref(
    app: Option<&crate::window_focus::FrontmostApp>,
) -> FrontmostAppRef {
    let Some(app) = app else {
        let (bundle_id, name) = crate::window_focus::frontmost_app_info().unwrap_or((None, None));
        return FrontmostAppRef {
            pid: None,
            bundle_id,
            name,
        };
    };
    FrontmostAppRef {
        pid: Some(app.pid),
        bundle_id: app.bundle_id.clone(),
        name: app.name.clone(),
    }
}
pub(in crate::runtime_bridge) fn remember_external_frontmost(
    runtime: &SparkRuntime,
    app: Option<&crate::window_focus::FrontmostApp>,
) {
    let Some(app) = app else {
        runtime.hub.set_frontmost_target(None, None, None);
        return;
    };
    if let Some(name) = app.name.clone().filter(|name| !name.is_empty()) {
        *lock_mutex(&runtime.clipboard_source_app) = Some(name);
    }
    runtime
        .hub
        .set_frontmost_target(Some(app.pid), app.name.clone(), app.bundle_id.clone());
}
pub(in crate::runtime_bridge) fn queue_plain_summon(
    runtime: &SparkRuntime,
    app: &FrontmostAppRef,
    files_enabled: bool,
) {
    // Finder, terminals, and editors keep the active-context probe. Every other app, including
    // browsers, keeps the 80ms text-field probe. The browser-tab probe is queued separately.
    let plugin_claims = runtime.hub.plugin_claims_context(app);
    let pending =
        match plan_plain_summon(app, files_enabled, plugin_claims) {
            PlainSummonPlan::ActiveContext => PendingSummon::ActiveContext(
                spawn_active_context_probe(&runtime.tokio, Arc::clone(&runtime.hub), app.clone()),
            ),
            PlainSummonPlan::Context => {
                PendingSummon::Context(spawn_context_probe(&runtime.tokio, app.clone()))
            }
            PlainSummonPlan::Empty => PendingSummon::Empty,
        };
    replace_pending(runtime, pending);
}
pub(in crate::runtime_bridge) fn browser_summon_target(
    app: Option<&crate::window_focus::FrontmostApp>,
) -> Option<BrowserSummonTarget> {
    let app = app?;
    let bundle_id = app.bundle_id.clone();
    let app_name = app.name.clone();
    spark_cap_browser::is_supported_browser(bundle_id.as_deref(), app_name.as_deref()).then_some(
        BrowserSummonTarget {
            bundle_id,
            app_name,
        },
    )
}
/// Supported browsers start a bounded active-tab read. Anything else drops the previous tab
/// immediately so a Finder, terminal, or editor summon cannot keep a stale URL.
pub(in crate::runtime_bridge) fn queue_browser_context(
    runtime: &SparkRuntime,
    app: Option<&crate::window_focus::FrontmostApp>,
) {
    let epoch = runtime.browser_probe_epoch.fetch_add(1, Ordering::SeqCst) + 1;
    if let Some(previous) = lock_mutex(&runtime.pending_browser).take() {
        previous.abort();
    }
    let Some(target) = browser_summon_target(app) else {
        runtime.hub.set_active_browser_context(None, None);
        return;
    };
    // Drop any previous page before the probe returns. The summon search waits for the fresh tab.
    runtime
        .hub
        .set_active_browser_context(target.bundle_id.clone(), None);
    let bundle_id = target.bundle_id.clone();
    let app_name = target.app_name.clone();
    let cancel = CancellationToken::new();
    let task_cancel = cancel.clone();
    let handle = runtime.tokio.spawn(async move {
        let mut probe = tokio::task::spawn_blocking(move || {
            spark_cap_browser::probe_active_tab_for_app(bundle_id.as_deref(), app_name.as_deref())
        });
        tokio::select! {
            biased;
            _ = task_cancel.cancelled() => {
                probe.abort();
                None
            }
            _ = tokio::time::sleep(BROWSER_TAB_PROBE_TIMEOUT) => {
                probe.abort();
                None
            }
            joined = &mut probe => joined.unwrap_or(None),
        }
    });
    *lock_mutex(&runtime.pending_browser) = Some(PendingBrowserProbe {
        epoch,
        bundle_id: target.bundle_id,
        cancel,
        handle,
    });
}
pub(in crate::runtime_bridge) fn invalidate_browser_probe(runtime: &SparkRuntime) {
    let _ = runtime.browser_probe_epoch.fetch_add(1, Ordering::SeqCst);
    if let Some(probe) = lock_mutex(&runtime.pending_browser).take() {
        probe.abort();
    }
}
pub(in crate::runtime_bridge) async fn resolve_browser_probe(
    probe: Option<PendingBrowserProbe>,
) -> Option<ResolvedBrowserProbe> {
    let probe = probe?;
    let PendingBrowserProbe {
        epoch,
        bundle_id,
        cancel,
        handle,
    } = probe;
    drop(cancel);
    let tab = handle.await.unwrap_or(None);
    Some(ResolvedBrowserProbe {
        epoch,
        bundle_id,
        tab,
    })
}
pub(in crate::runtime_bridge) fn apply_browser_probe(
    runtime: &SparkRuntime,
    probe: Option<ResolvedBrowserProbe>,
) {
    let Some(probe) = probe else {
        return;
    };
    if runtime.browser_probe_epoch.load(Ordering::SeqCst) != probe.epoch {
        return;
    }
    runtime
        .hub
        .set_active_browser_context(probe.bundle_id, probe.tab);
}
/// Plugin context providers run first; the built-in registry is the fallback.
pub(in crate::runtime_bridge) fn spawn_active_context_probe(
    runtime: &tokio::runtime::Runtime,
    hub: Arc<PluginHub>,
    app: FrontmostAppRef,
) -> tokio::task::JoinHandle<Option<ActiveContext>> {
    runtime.spawn(super::context_probe::probe_active_context(hub, app))
}
pub(in crate::runtime_bridge) fn spawn_context_probe(
    runtime: &tokio::runtime::Runtime,
    app: FrontmostAppRef,
) -> tokio::task::JoinHandle<SummonContext> {
    runtime.spawn(SummonContext::detect_for_app(Some(app)))
}
pub(in crate::runtime_bridge) fn replace_pending(runtime: &SparkRuntime, next: PendingSummon) {
    if let Some(previous) = lock_mutex(&runtime.pending_summon).replace(next) {
        previous.abort();
    }
}
pub(in crate::runtime_bridge) fn emit_summon_refresh() {
    spark_core::invalidate_os_permission_cache();
    if let Some(handle) = APP_HANDLE.get() {
        let _ = handle.emit_plugin_event("spark-host", "refresh-summon", "");
    }
}
pub(crate) fn cancel_runtime() {
    install().scope.cancel();
}
pub(in crate::runtime_bridge) async fn resolve_pending(
    pending: Option<PendingSummon>,
) -> ResolvedSummon {
    match pending {
        Some(PendingSummon::Trigger(trigger)) => ResolvedSummon::Trigger(trigger),
        Some(PendingSummon::Context(handle)) => {
            ResolvedSummon::Context(handle.await.unwrap_or_default())
        }
        Some(PendingSummon::ActiveContext(handle)) => match handle.await.unwrap_or(None) {
            Some(active) => ResolvedSummon::Active(active),
            None => ResolvedSummon::Empty,
        },
        Some(PendingSummon::Empty) | None => ResolvedSummon::Empty,
    }
}
