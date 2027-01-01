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
use super::mapping::*;
use super::pasteboard::*;
use super::plugin_actions::*;
use super::preview::*;
use super::runtime::*;
use super::search::*;
use super::summon::*;
use super::triggers::*;
use super::types::*;
use super::{commit_after_debounce, debounce_delay_for_query, supersede_debounce};

pub fn install() -> Arc<SparkRuntime> {
    #[cfg(test)]
    isolate_test_runtime_dirs();
    crate::app_icons::prefetch_action_icons();
    RUNTIME
        .get_or_init(|| {
            let runtime = Arc::new(SparkRuntime::boot());
            runtime.spawn_clipboard_watcher();
            runtime
        })
        .clone()
}
pub fn install_app_handle(handle: AppHandle) {
    let _ = APP_HANDLE.set(handle.clone());
    if let Some(runtime) = RUNTIME.get() {
        runtime.updater.attach_app_handle(handle.clone());
        runtime.autostart.attach_app_handle(handle);
    }
}
pub fn current_app_handle() -> Option<AppHandle> {
    APP_HANDLE.get().cloned()
}
/// Returns the user's configured startup shortcut directly. Conflicting OS
/// shortcuts (such as `Ctrl+Space` or `Cmd+Space`) are preempted by
/// [`crate::hotkey_backend::PreemptingHotkeyBackend`] instead of aborting boot.
pub fn safe_startup_hotkey() -> String {
    let runtime = install();
    let status = runtime.with_hotkeys(|manager| manager.inspect_status());
    status.active_hotkey
}
pub fn enabled_plugin_hotkeys() -> Vec<PluginHotkeyBinding> {
    let runtime = install();
    lock_mutex(&runtime.plugin_hotkeys).enabled_bindings()
}
pub fn trigger_for_hotkey_id(hotkey_id: &str) -> Option<String> {
    let runtime = install();
    lock_mutex(&runtime.plugin_hotkeys)
        .trigger_for_hotkey_id(hotkey_id)
        .map(ToString::to_string)
}
pub fn show_launcher() {
    crate::window_focus::note_launcher_shown();
    LAUNCHER_VISIBLE.store(true, Ordering::SeqCst);
    if let Some(handle) = APP_HANDLE.get() {
        let label = draki_runtime::PRIMARY_WINDOW_LABEL.to_string();
        let _ = handle.window(WindowCommand::Target {
            label: label.clone(),
            command: Box::new(WindowCommand::SetVisible(true)),
        });
        let _ = handle.window(WindowCommand::Target {
            label: label.clone(),
            command: Box::new(WindowCommand::Focus),
        });
        let _ = handle.window(WindowCommand::Target {
            label,
            command: Box::new(WindowCommand::FocusInput {
                id: "spark-query".to_string(),
            }),
        });
    }
}
pub fn launcher_is_visible() -> bool {
    LAUNCHER_VISIBLE.load(Ordering::SeqCst)
}
pub fn hide_launcher() {
    crate::window_focus::dismiss_quick_look_panel();
    LAUNCHER_VISIBLE.store(false, Ordering::SeqCst);
    if let Some(handle) = APP_HANDLE.get() {
        let _ = handle.window(WindowCommand::SetVisible(false));
    }
}
pub fn toggle_launcher() {
    if launcher_is_visible() {
        hide_launcher();
    } else {
        summon_launcher();
    }
}
/// Shows Spark and probes whether the user's previous focus was inside a text field (<= 80ms),
/// updating the UI lazily to promote Clipboard History / Snippets when applicable.
///
/// A supported browser also starts an active-tab probe. That probe runs beside the text-field
/// probe and is applied before the summon search snapshot.
pub fn summon_launcher() {
    let runtime = install();
    let front = crate::window_focus::external_frontmost_app();
    remember_external_frontmost(&runtime, front.as_ref());
    let app_ref = frontmost_app_ref(front.as_ref());
    queue_browser_context(&runtime, front.as_ref());
    queue_plain_summon(&runtime, &app_ref, runtime.hub.is_core_enabled("files"));
    show_launcher();
    emit_summon_refresh();
}
/// Shows Spark and jumps directly into a plugin trigger (e.g. `Alt+Cmd+V` / `Ctrl+Shift+V` -> `cb `).
///
/// An explicit trigger wins over a directory browse that was queued earlier. The frontmost app
/// is still captured so a supported browser can seed its active tab before search.
pub fn summon_with_trigger(trigger: &str) {
    let runtime = install();
    let front = crate::window_focus::external_frontmost_app();
    remember_external_frontmost(&runtime, front.as_ref());
    queue_browser_context(&runtime, front.as_ref());
    replace_pending(&runtime, PendingSummon::Trigger(trigger.to_string()));
    show_launcher();
    emit_summon_refresh();
}
/// Toggles a file or folder in the multi-file buffer and returns the toast plus new count.
pub fn toggle_buffered_path(path: &str) -> (String, usize) {
    let runtime = install();
    let buffer = lock_mutex(&runtime.file_buffer);
    let change = buffer.toggle(PathBuf::from(path));
    let count = buffer.len();
    (buffer_toggle_toast(change), count)
}
#[cfg(test)]
pub(crate) fn clear_file_buffer_for_test() {
    lock_mutex(&install().file_buffer).clear();
}
/// True when the queued summon is an explicit plugin trigger such as `cb `.
pub fn pending_summon_is_explicit() -> bool {
    matches!(
        lock_mutex(&install().pending_summon).as_ref(),
        Some(PendingSummon::Trigger(_))
    )
}
/// Drops a queued summon, aborting any context or focus probe still in flight.
pub fn discard_pending_summon() {
    let runtime = install();
    if let Some(pending) = lock_mutex(&runtime.pending_summon).take() {
        pending.abort();
    }
    invalidate_browser_probe(&runtime);
}
/// Drains any pending global-hotkey summon trigger (such as `cb `), frontmost-app context,
/// or focus probe and returns the refreshed search snapshot.
///
/// The search generation is reserved before the probe is awaited. Typing during that wait
/// moves the generation forward, so this result comes back [`SearchSnapshot::stale`] and
/// cannot replace the user's query.
pub fn take_pending_summon_async() -> SearchFuture {
    let runtime = install();
    let generation = runtime.begin_search();
    Box::pin(async move {
        let runtime_handle = Arc::clone(&runtime);
        let joined = runtime.tokio.spawn(async move {
            let pending = lock_mutex(&runtime_handle.pending_summon).take();
            let browser = lock_mutex(&runtime_handle.pending_browser).take();
            // The text-field probe (<= 80ms) and the browser-tab probe were both started at
            // summon. Join them so a browser summon stays instant and neither waits on the other.
            let (resolved, browser) =
                tokio::join!(resolve_pending(pending), resolve_browser_probe(browser),);
            let _flight = runtime_handle.search_flight.lock().await;
            apply_browser_probe(&runtime_handle, browser);
            if !runtime_handle.is_latest_generation(generation) {
                return SearchSnapshot::stale();
            }
            let navigation = match &resolved {
                ResolvedSummon::Active(active) => Some(active_context_navigation(active)),
                _ => None,
            };
            if let Some(navigation) = &navigation {
                runtime_handle.hub.set_active_context(
                    navigation.directory.clone(),
                    navigation.selected_files.clone(),
                );
            }
            let (query, ctx, select_path) = match resolved {
                ResolvedSummon::Trigger(query) => {
                    (query, runtime_handle.current_summon_ctx(), None)
                }
                ResolvedSummon::Context(ctx) => {
                    *lock_mutex(&runtime_handle.summon_ctx) = ctx.clone();
                    (String::new(), ctx, None)
                }
                ResolvedSummon::Active(active) => {
                    let navigation = active_context_navigation(&active);
                    let mut ctx = runtime_handle.current_summon_ctx();
                    ctx.pin_path = navigation.select_path.clone();
                    (navigation.query, ctx, navigation.select_path)
                }
                ResolvedSummon::Empty => (String::new(), runtime_handle.current_summon_ctx(), None),
            };
            let mut snapshot = runtime_handle
                .search_snapshot_with(generation, &query, ctx)
                .await;
            if let Some(navigation) = navigation
                && !snapshot.stale
            {
                runtime_handle
                    .hub
                    .set_active_context(navigation.directory, navigation.selected_files);
            }
            if snapshot.stale {
                return snapshot;
            }
            snapshot.select_path = select_path;
            snapshot
        });
        joined.await.unwrap_or_else(|_| SearchSnapshot::stale())
    })
}

#[cfg(test)]
pub(crate) struct LauncherVisibilityGuard {
    previous: bool,
}

#[cfg(test)]
impl LauncherVisibilityGuard {
    pub(crate) fn set(visible: bool) -> Self {
        let previous = LAUNCHER_VISIBLE.swap(visible, Ordering::SeqCst);
        Self { previous }
    }
}

#[cfg(test)]
impl Drop for LauncherVisibilityGuard {
    fn drop(&mut self) {
        LAUNCHER_VISIBLE.store(self.previous, Ordering::SeqCst);
    }
}
