//! Race-free host facade for Spark search, unified plugins, clipboard history, and launcher hotkeys.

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

pub use crate::plugin_hub::PluginCard;
use crate::plugin_hub::PluginHub;

#[path = "search_debounce.rs"]
mod search_debounce;

use search_debounce::{commit_after_debounce, debounce_delay_for_query, supersede_debounce};

const SEARCH_LIMIT: usize = 16;
const CLIPBOARD_POLL_FAST: Duration = Duration::from_millis(400);
const CLIPBOARD_POLL_IDLE: Duration = Duration::from_millis(1200);
const CLIPBOARD_IMAGE_FALLBACK: Duration = Duration::from_secs(2);
const BROWSER_TAB_PROBE_TIMEOUT: Duration = Duration::from_millis(350);

type OsClipboard = ClipboardPlugin<SystemClipboard, DummyClipboardListener>;
type BoxedFuture<T> = Pin<Box<dyn std::future::Future<Output = T> + Send>>;

pub type SearchFuture = BoxedFuture<SearchSnapshot>;
pub type BootstrapFuture = BoxedFuture<BootstrapSnapshot>;
pub type ActionFuture = BoxedFuture<ActionFeedback>;
pub type PreviewFuture = BoxedFuture<FilePreviewSnapshot>;
pub type LeapFuture = BoxedFuture<LeapOutcome>;

/// Result of a Normal-mode Leap action. One future type so preview, search, and
/// activation can share a single shortcut binding.
#[derive(Debug, Clone)]
pub enum LeapOutcome {
    Idle,
    Search(SearchSnapshot),
    Preview(PreviewSnapshot),
    Action(ActionFeedback),
}

pub fn leap_idle() -> LeapFuture {
    Box::pin(async { LeapOutcome::Idle })
}

pub fn leap_preview(future: PreviewFuture) -> LeapFuture {
    Box::pin(async move { LeapOutcome::Preview(future.await) })
}

pub fn leap_action(future: ActionFuture) -> LeapFuture {
    Box::pin(async move { LeapOutcome::Action(future.await) })
}

static RUNTIME: OnceLock<Arc<SparkRuntime>> = OnceLock::new();
static APP_HANDLE: OnceLock<AppHandle> = OnceLock::new();
static LAUNCHER_VISIBLE: AtomicBool = AtomicBool::new(true);
static PREVIEW_GEN: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone)]
pub struct PreviewDirEntrySnapshot {
    pub name: String,
    pub path: String,
    pub is_dir: bool,
    pub meta: String,
}

#[derive(Debug, Clone)]
pub struct PreviewSnapshot {
    pub stale: bool,
    pub path: String,
    pub name: String,
    pub kind: String,
    pub language: String,
    pub summary: String,
    pub markdown: String,
    pub entries: Vec<PreviewDirEntrySnapshot>,
    pub truncated: bool,
    pub image_path: String,
    pub width: u32,
    pub height: u32,
    pub page: u32,
    pub page_count: u32,
    pub duration_ms: u64,
}

/// Alias used by the launcher when propagating rich file previews.
pub type FilePreviewSnapshot = PreviewSnapshot;

impl PreviewSnapshot {
    pub fn stale() -> Self {
        Self {
            stale: true,
            path: String::new(),
            name: String::new(),
            kind: String::new(),
            language: String::new(),
            summary: String::new(),
            markdown: String::new(),
            entries: Vec::new(),
            truncated: false,
            image_path: String::new(),
            width: 0,
            height: 0,
            page: 0,
            page_count: 0,
            duration_ms: 0,
        }
    }

    fn from_core(preview: FilePreview) -> Self {
        Self {
            stale: false,
            path: preview.path,
            name: preview.name,
            kind: preview.kind,
            language: preview.language,
            summary: preview.summary,
            markdown: preview.markdown,
            entries: preview
                .entries
                .into_iter()
                .map(|entry| PreviewDirEntrySnapshot {
                    name: entry.name,
                    path: entry.path,
                    is_dir: entry.is_dir,
                    meta: entry.meta,
                })
                .collect(),
            truncated: preview.truncated,
            image_path: preview.image_path,
            width: preview.width,
            height: preview.height,
            page: preview.page,
            page_count: preview.page_count,
            duration_ms: preview.duration_ms,
        }
    }
}

#[derive(Debug, Clone)]
pub struct SnapshotItem {
    pub id: String,
    pub title: String,
    pub subtitle: String,
    pub kind: String,
    pub icon_key: String,
    pub icon_path: String,
    pub badge: String,
    pub path: String,
    pub preview_text: String,
    pub autocomplete: String,
    pub primary_action: String,
    pub can_reveal: bool,
    pub can_copy_path: bool,
    pub secondary_actions: Vec<SecondaryActionSnapshot>,
    pub control_kind: String,
    pub control_checked: bool,
    pub control_value: String,
    pub control_options: Vec<ControlChoiceSnapshot>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SecondaryActionSnapshot {
    pub id: String,
    pub label: String,
    pub shortcut_hint: String,
    pub icon_key: String,
    pub icon_path: String,
    pub tooltip: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ControlChoiceSnapshot {
    pub value: String,
    pub label: String,
}

#[derive(Debug, Clone)]
pub struct PluginHotkeyCard {
    pub plugin_id: String,
    pub label: String,
    pub trigger: String,
    pub shortcut: String,
    pub enabled: bool,
}

#[derive(Debug, Clone)]
pub struct SearchSnapshot {
    pub stale: bool,
    pub query: String,
    pub trigger_kind: String,
    pub trigger_label: String,
    pub trigger_keyword: String,
    pub trigger_placeholder: String,
    pub items: Vec<SnapshotItem>,
    pub plugins: Vec<PluginCard>,
    pub status_hint: String,
    /// Finder child to highlight after a directory browse. Empty summons leave this unset.
    pub select_path: Option<String>,
    pub buffer_count: usize,
}

impl SearchSnapshot {
    pub fn stale() -> Self {
        Self {
            stale: true,
            query: String::new(),
            trigger_kind: "none".to_string(),
            trigger_label: String::new(),
            trigger_keyword: String::new(),
            trigger_placeholder: String::new(),
            items: Vec::new(),
            plugins: Vec::new(),
            status_hint: String::new(),
            select_path: None,
            buffer_count: 0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BrowserSourceCard {
    pub id: String,
    pub name: String,
    pub enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SnippetCard {
    pub id: String,
    pub name: String,
    pub keywords: Vec<String>,
    pub body: String,
}

#[derive(Debug, Clone)]
pub struct BootstrapSnapshot {
    pub active_hotkey: String,
    pub spotlight_conflict: bool,
    pub spotlight_disabled_by_spark: bool,
    pub hotkey_guidance: String,
    pub show_onboarding: bool,
    pub github_token_saved: bool,
    pub plugins: Vec<PluginCard>,
    pub plugin_hotkeys: Vec<PluginHotkeyCard>,
    pub browser_sources: Vec<BrowserSourceCard>,
    pub snippets: Vec<SnippetCard>,
    pub search: SearchSnapshot,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SnippetFillField {
    pub index: u32,
    pub label: String,
    pub value: String,
}

#[derive(Debug, Clone)]
pub struct ActionFeedback {
    pub toast: String,
    pub refresh: bool,
    pub search: SearchSnapshot,
    pub snippet_fill_id: String,
    pub snippet_fill_name: String,
    pub snippet_fill_body: String,
    pub snippet_fill_clipboard: String,
    pub snippet_fill_fields: Vec<SnippetFillField>,
}

impl ActionFeedback {
    pub fn toast(message: impl Into<String>) -> Self {
        Self {
            toast: message.into(),
            refresh: false,
            search: SearchSnapshot::stale(),
            snippet_fill_id: String::new(),
            snippet_fill_name: String::new(),
            snippet_fill_body: String::new(),
            snippet_fill_clipboard: String::new(),
            snippet_fill_fields: Vec::new(),
        }
    }

    fn refreshed(toast: impl Into<String>, search: SearchSnapshot) -> Self {
        Self {
            toast: toast.into(),
            refresh: true,
            search,
            ..Self::toast(String::new())
        }
    }
}

#[derive(Debug, Clone)]
pub struct HotkeyView {
    pub active_hotkey: String,
    pub spotlight_conflict: bool,
    pub spotlight_disabled_by_spark: bool,
    pub hotkey_guidance: String,
    pub show_onboarding: bool,
}

struct LatestSearch {
    generation: u64,
    query: String,
    items: Vec<SearchItem>,
}

pub struct SparkRuntime {
    tokio: tokio::runtime::Runtime,
    engine: SparkEngine,
    hub: Arc<PluginHub>,
    opener: Mutex<OpenerPlugin>,
    clipboard_io: Mutex<Option<OsClipboard>>,
    hotkeys: Mutex<HotkeySetupManager>,
    plugin_hotkeys: Mutex<PluginHotkeyStore>,
    summon_ctx: Mutex<SummonContext>,
    pending_summon: Mutex<Option<PendingSummon>>,
    pending_browser: Mutex<Option<PendingBrowserProbe>>,
    browser_probe_epoch: AtomicU64,
    scope: TaskScope,
    latest: Mutex<LatestSearch>,
    preview_cancel: Mutex<Option<CancellationToken>>,
    search_debounce_cancel: Mutex<Option<CancellationToken>>,
    search_flight: tokio::sync::Mutex<()>,
    token_marker: PathBuf,
    file_buffer: Mutex<FileBuffer>,
    clipboard_source_app: Mutex<Option<String>>,
}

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
    let _ = APP_HANDLE.set(handle);
}

pub fn current_app_handle() -> Option<AppHandle> {
    APP_HANDLE.get().cloned()
}

/// Returns a safe startup shortcut that will not crash `GlobalHotkeyPlugin::on_boot`
/// if macOS Spotlight currently still owns `Cmd+Space`.
pub fn safe_startup_hotkey() -> String {
    let runtime = install();
    let status = runtime.with_hotkeys(|manager| manager.inspect_status());
    let wants_cmd_space = status.active_hotkey.eq_ignore_ascii_case("Cmd+Space");
    if wants_cmd_space && (status.macos_spotlight_enabled || status.input_source_conflict) {
        return "Alt+Space".to_string();
    }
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
    let delay = debounce_delay_for_query(&query, &runtime.engine.plugin_triggers());
    let cancel = permit.cancel.clone();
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
                github_token_saved: task_runtime.token_marker.is_file(),
                plugins: search.plugins.clone(),
                plugin_hotkeys: task_runtime.plugin_hotkey_cards(),
                browser_sources: task_runtime
                    .hub
                    .list_browser_sources()
                    .into_iter()
                    .map(map_browser_source)
                    .collect(),
                snippets: task_runtime
                    .hub
                    .list_snippets()
                    .into_iter()
                    .map(map_snippet)
                    .collect(),
                search,
            }
        });
        joined.await.unwrap_or_else(|_| BootstrapSnapshot {
            active_hotkey: "Alt+Space".to_string(),
            spotlight_conflict: false,
            spotlight_disabled_by_spark: false,
            hotkey_guidance: String::new(),
            show_onboarding: false,
            github_token_saved: false,
            plugins: Vec::new(),
            plugin_hotkeys: Vec::new(),
            browser_sources: Vec::new(),
            snippets: Vec::new(),
            search: SearchSnapshot::stale(),
        })
    })
}

pub fn reload_and_search(query: String) -> SearchFuture {
    let runtime = install();
    let generation = runtime.begin_search();
    Box::pin(async move {
        let task_runtime = Arc::clone(&runtime);
        let joined = runtime.tokio.spawn(async move {
            task_runtime.engine.reload_apps();
            task_runtime.search_snapshot(generation, &query).await
        });
        joined.await.unwrap_or_else(|_| SearchSnapshot::stale())
    })
}

pub fn activate_async(id: String) -> ActionFuture {
    let runtime = install();
    Box::pin(async move {
        let task_runtime = Arc::clone(&runtime);
        let joined = runtime
            .tokio
            .spawn(async move { task_runtime.perform_activation(&id).await });
        joined
            .await
            .unwrap_or_else(|_| ActionFeedback::toast("Action failed"))
    })
}

const SECONDARY_REENTRY: Duration = Duration::from_millis(400);

fn secondary_slot_guard() -> &'static Mutex<Option<(usize, std::time::Instant)>> {
    static GUARD: Mutex<Option<(usize, std::time::Instant)>> = Mutex::new(None);
    &GUARD
}

pub(crate) fn claim_secondary_slot_at(slot: usize, now: std::time::Instant) -> bool {
    let mut guard = lock_mutex(secondary_slot_guard());
    if let Some((previous, at)) = *guard
        && previous == slot
        && now.saturating_duration_since(at) < SECONDARY_REENTRY
    {
        return false;
    }
    *guard = Some((slot, now));
    true
}

fn claim_secondary_slot(slot: usize) -> bool {
    claim_secondary_slot_at(slot, std::time::Instant::now())
}

#[cfg(test)]
fn reset_secondary_slot_guard() {
    *lock_mutex(secondary_slot_guard()) = None;
}

/// Runs one plugin-declared footer slot. A repeat of the same slot inside 400ms
/// is swallowed so a held `Alt+1`…`Alt+5` does not fire again.
pub fn activate_secondary_async(item_id: String, slot: usize) -> ActionFuture {
    if !claim_secondary_slot(slot) {
        return idle_action(String::new());
    }
    let runtime = install();
    Box::pin(async move {
        let task_runtime = Arc::clone(&runtime);
        let joined = runtime
            .tokio
            .spawn(async move { task_runtime.perform_secondary(&item_id, slot).await });
        joined
            .await
            .unwrap_or_else(|_| ActionFeedback::toast("Action failed"))
    })
}

/// Runs the inline toggle or the choice whose value matches `value`.
/// The host resolves the real [`ItemAction`] from the latest search. The UI
/// never supplies a command string.
pub fn activate_control_async(item_id: String, value: String) -> ActionFuture {
    let runtime = install();
    Box::pin(async move {
        let task_runtime = Arc::clone(&runtime);
        let joined = runtime
            .tokio
            .spawn(async move { task_runtime.perform_control(&item_id, &value).await });
        joined
            .await
            .unwrap_or_else(|_| ActionFeedback::toast("Action failed"))
    })
}

pub fn idle_action(message: impl Into<String>) -> ActionFuture {
    let message = message.into();
    Box::pin(async move { ActionFeedback::toast(message) })
}

pub fn stale_preview() -> PreviewFuture {
    Box::pin(async { PreviewSnapshot::stale() })
}

/// Asynchronously loads a bounded directory listing or syntax-highlighted file preview,
/// cancelling any superseded preview request immediately so arrow-key scrolling stays smooth.
pub fn load_preview_async(path: String) -> PreviewFuture {
    load_preview_page_async(path, 1)
}

/// Loads one page of a rich preview, sharing the preview generation token with
/// [`load_preview_async`] so a newer selection cancels the in-flight page.
pub fn preview_file_page_async(path: String, page: u32) -> PreviewFuture {
    load_preview_page_async(path, page.max(1))
}

fn load_preview_page_async(path: String, page: u32) -> PreviewFuture {
    let trimmed = path.trim().to_string();
    if trimmed.is_empty() {
        return stale_preview();
    }
    let runtime = install();
    let generation = PREVIEW_GEN.fetch_add(1, Ordering::AcqRel) + 1;
    let cancel = runtime.scope.token().child_token();
    {
        let mut active = lock_mutex(&runtime.preview_cancel);
        if let Some(prev) = active.replace(cancel.clone()) {
            prev.cancel();
        }
    }
    Box::pin(async move {
        let joined = runtime.tokio.spawn(async move {
            let preview = tokio::select! {
                biased;
                _ = cancel.cancelled() => None,
                preview = preview_path_page_async(PathBuf::from(trimmed), page, cancel.clone()) => preview,
            };
            if cancel.is_cancelled() || PREVIEW_GEN.load(Ordering::Acquire) != generation {
                return PreviewSnapshot::stale();
            }
            preview.map_or_else(PreviewSnapshot::stale, PreviewSnapshot::from_core)
        });
        joined.await.unwrap_or_else(|_| PreviewSnapshot::stale())
    })
}

/// Asks the primary window to open macOS Quick Look for an existing file.
///
/// Non-files and empty paths are ignored. The host no-ops the panel off macOS.
pub fn quick_look_file(path: &str) -> bool {
    let trimmed = path.trim();
    if trimmed.is_empty() {
        return false;
    }
    let path_buf = Path::new(trimmed);
    if !path_buf.is_file() {
        return false;
    }
    let absolute = path_buf
        .canonicalize()
        .unwrap_or_else(|_| path_buf.to_path_buf());
    let text = absolute.to_string_lossy().into_owned();
    #[cfg(test)]
    lock_mutex(&QUICK_LOOK_LOG).push(text.clone());
    if let Some(handle) = APP_HANDLE.get() {
        crate::window_focus::note_quick_look_opened();
        let _ = handle.window(WindowCommand::PreviewFile { path: text });
    }
    true
}

#[cfg(test)]
static QUICK_LOOK_LOG: Mutex<Vec<String>> = Mutex::new(Vec::new());

#[cfg(test)]
pub(crate) fn take_quick_look_log() -> Vec<String> {
    std::mem::take(&mut *lock_mutex(&QUICK_LOOK_LOG))
}

pub fn reveal_path(path: &str) -> anyhow::Result<()> {
    install().reveal_path_inner(path)
}

pub fn copy_text(text: &str) -> anyhow::Result<()> {
    install().copy_text_inner(text)
}

/// Fields needed to yank a result without consulting the open preview pane.
pub struct YankSource<'a> {
    pub kind: &'a str,
    pub title: &'a str,
    pub subtitle: &'a str,
    pub path: &'a str,
    pub preview_text: &'a str,
    pub badge: &'a str,
    pub icon_key: &'a str,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct YankedValue {
    pub text: String,
    pub toast: String,
}

fn yank_nonempty(value: &str) -> Option<&str> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed)
    }
}

/// Smart yank of the selected item's primary value.
///
/// File, folder, and app rows yield a path. Web rows yield a URL. Calculator rows
/// yield the result. Clipboard and snippet rows yield text. Anything else falls
/// back through preview text, path, subtitle, then title. The open preview path
/// is intentionally not an input.
pub fn yank_selected_value(item: &YankSource<'_>) -> Option<YankedValue> {
    let kind = item.kind;
    let snippet = item.badge.eq_ignore_ascii_case("snippet")
        || item.icon_key.eq_ignore_ascii_case("snippet")
        || kind.eq_ignore_ascii_case("snippet");
    let (text, toast) = if matches!(kind, "file" | "folder" | "directory" | "app") {
        (
            yank_nonempty(item.path)
                .or_else(|| yank_nonempty(item.preview_text))
                .or_else(|| yank_nonempty(item.subtitle))
                .or_else(|| yank_nonempty(item.title))?,
            "Copied path",
        )
    } else if kind == "web" {
        (
            yank_nonempty(item.subtitle)
                .or_else(|| yank_nonempty(item.path))
                .or_else(|| yank_nonempty(item.preview_text))
                .or_else(|| yank_nonempty(item.title))?,
            "Copied URL",
        )
    } else if kind == "calc" {
        (
            yank_nonempty(item.title)
                .or_else(|| yank_nonempty(item.preview_text))
                .or_else(|| yank_nonempty(item.subtitle))?,
            "Copied result",
        )
    } else if kind == "clipboard" || snippet {
        (
            yank_nonempty(item.preview_text)
                .or_else(|| yank_nonempty(item.subtitle))
                .or_else(|| yank_nonempty(item.title))?,
            "Copied text",
        )
    } else {
        let text = yank_nonempty(item.preview_text)
            .or_else(|| yank_nonempty(item.path))
            .or_else(|| yank_nonempty(item.subtitle))
            .or_else(|| yank_nonempty(item.title))?;
        let toast = if yank_nonempty(item.path).is_some_and(|path| path == text) {
            "Copied path"
        } else if text.contains("://") {
            "Copied URL"
        } else {
            "Copied text"
        };
        (text, toast)
    };
    Some(YankedValue {
        text: text.to_string(),
        toast: toast.to_string(),
    })
}

pub fn toggle_plugin(id: &str, enabled: bool) -> anyhow::Result<Vec<PluginCard>> {
    let runtime = install();
    runtime
        .hub
        .set_enabled(id, enabled, Some(&runtime.engine))?;
    Ok(runtime.hub.list_cards())
}

pub fn toggle_browser_source(id: &str, enabled: bool) -> anyhow::Result<Vec<BrowserSourceCard>> {
    let runtime = install();
    Ok(runtime
        .hub
        .set_browser_source_enabled(id, enabled)?
        .into_iter()
        .map(map_browser_source)
        .collect())
}

pub fn save_snippet(
    id: Option<String>,
    name: String,
    keywords: Vec<String>,
    body: String,
) -> anyhow::Result<Vec<SnippetCard>> {
    let runtime = install();
    Ok(runtime
        .hub
        .upsert_snippet(id, name, keywords, body)?
        .into_iter()
        .map(map_snippet)
        .collect())
}

pub fn delete_snippet(id: &str) -> anyhow::Result<Vec<SnippetCard>> {
    let runtime = install();
    Ok(runtime
        .hub
        .delete_snippet(id)?
        .into_iter()
        .map(map_snippet)
        .collect())
}

/// VS Code, Cursor, Windsurf, and Neovim snippet directories for the next Settings wave.
#[allow(dead_code)]
pub fn discover_vscode_snippet_sources() -> Vec<spark_plugins_builtin::SnippetImportSource> {
    install().hub.discover_vscode_snippet_sources()
}

/// Import a VS Code-compatible snippet file or directory into Spark.
#[allow(dead_code)]
pub fn import_vscode_snippets(
    path: &Path,
) -> anyhow::Result<spark_plugins_builtin::SnippetImportReport> {
    install().hub.import_vscode_snippets(path)
}

pub fn open_snippets_file() -> anyhow::Result<()> {
    let runtime = install();
    let path = runtime.hub.snippets_file_path();
    if !path.is_file() {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let snippets = runtime.hub.list_snippets();
        let bytes = serde_json::to_vec_pretty(&serde_json::json!({ "snippets": snippets }))
            .context("encode snippets.json")?;
        std::fs::write(&path, bytes).with_context(|| format!("write {}", path.display()))?;
    }
    runtime.open_path(&path.to_string_lossy())
}

pub fn toggle_plugin_hotkey(
    plugin_id: &str,
    enabled: bool,
) -> anyhow::Result<Vec<PluginHotkeyCard>> {
    let runtime = install();
    let mut store = lock_mutex(&runtime.plugin_hotkeys);
    let shortcut = store
        .bindings()
        .iter()
        .find(|binding| binding.plugin_id == plugin_id)
        .map(|binding| binding.shortcut.clone())
        .with_context(|| format!("unknown plugin hotkey `{plugin_id}`"))?;
    store.set_binding(plugin_id, &shortcut, enabled)?;
    Ok(store.bindings().iter().map(map_hotkey_card).collect())
}

pub fn open_keyboard_settings() -> anyhow::Result<HotkeyView> {
    HotkeySetupManager::open_macos_keyboard_settings()?;
    Ok(install().hotkey_view())
}

pub fn disable_spotlight_and_bind_cmd_space() -> anyhow::Result<HotkeyView> {
    install().with_hotkeys(|manager| {
        let status = manager.disable_macos_spotlight_hotkey()?;
        Ok(view_from_status(status))
    })
}

pub fn restore_spotlight_hotkey() -> anyhow::Result<HotkeyView> {
    install().with_hotkeys(|manager| {
        let status = manager.restore_macos_spotlight_hotkey()?;
        Ok(view_from_status(status))
    })
}

pub fn choose_custom_hotkey(shortcut: &str) -> anyhow::Result<HotkeyView> {
    install().with_hotkeys(|manager| {
        let status = manager.set_custom_hotkey(shortcut)?;
        Ok(view_from_status(status))
    })
}

pub fn dismiss_onboarding() -> anyhow::Result<HotkeyView> {
    install().with_hotkeys(|manager| {
        manager.complete_onboarding()?;
        Ok(view_from_status(manager.inspect_status()))
    })
}

pub fn save_github_token(token: &str) -> anyhow::Result<()> {
    let runtime = install();
    let host = runtime
        .hub
        .wasm_host()
        .context("plugin host is not available")?;
    let plugin_id = github_plugin_id(host);
    let saved_token = host.set_plugin_kv(&plugin_id, "token", token);
    let saved_github = host.set_plugin_kv(&plugin_id, "github_token", token);
    saved_token.or(saved_github)?;
    if let Some(parent) = runtime.token_marker.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(&runtime.token_marker, b"1\n")?;
    Ok(())
}

impl SparkRuntime {
    fn boot() -> Self {
        let tokio = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("spark")
            .enable_all()
            .build()
            .expect("spark tokio runtime");

        let config_dir = spark_config_dir();
        let data_dir = spark_data_dir();
        let _ = std::fs::create_dir_all(&config_dir);
        let _ = std::fs::create_dir_all(&data_dir);

        let clipboard = match ClipboardStore::open(&data_dir.join("clipboard.sqlite")) {
            Ok(store) => Arc::new(store),
            Err(err) => {
                eprintln!("spark: clipboard database unavailable ({err}); using memory");
                Arc::new(ClipboardStore::open_in_memory().expect("in-memory clipboard database"))
            }
        };

        let cache_dir = data_dir.join("wasm-cache");
        let plugin_data_dir = data_dir.join("plugin-data");
        let _ = std::fs::create_dir_all(&cache_dir);
        let _ = std::fs::create_dir_all(&plugin_data_dir);
        let wasm_host = {
            let _runtime = tokio.enter();
            match WasmPluginHost::new(plugin_directories(), cache_dir, plugin_data_dir) {
                Ok(host) => Some(Arc::new(host)),
                Err(err) => {
                    eprintln!("spark: wasm plugins unavailable: {err}");
                    None
                }
            }
        };

        let hub = Arc::new(PluginHub::new(config_dir.clone(), wasm_host));
        let engine = SparkEngine::new(clipboard, Arc::clone(&hub) as Arc<dyn AsyncPluginProvider>);
        hub.apply_core_states(&engine);

        let clipboard_io = Mutex::new(match ClipboardPlugin::system() {
            Ok(plugin) => Some(plugin),
            Err(err) => {
                eprintln!("spark: system clipboard unavailable: {err}");
                None
            }
        });

        Self {
            tokio,
            engine,
            hub,
            opener: Mutex::new(OpenerPlugin::system()),
            clipboard_io,
            hotkeys: Mutex::new(HotkeySetupManager::load_or_default(&config_dir)),
            plugin_hotkeys: Mutex::new(PluginHotkeyStore::load_or_default(&config_dir)),
            summon_ctx: Mutex::new(SummonContext::default()),
            pending_summon: Mutex::new(None),
            pending_browser: Mutex::new(None),
            browser_probe_epoch: AtomicU64::new(0),
            scope: TaskScope::new(),
            latest: Mutex::new(LatestSearch {
                generation: 0,
                query: String::new(),
                items: Vec::new(),
            }),
            preview_cancel: Mutex::new(None),
            search_debounce_cancel: Mutex::new(None),
            search_flight: tokio::sync::Mutex::new(()),
            token_marker: data_dir.join("github-token.present"),
            file_buffer: Mutex::new(FileBuffer::new()),
            clipboard_source_app: Mutex::new(None),
        }
    }

    fn spawn_clipboard_watcher(self: &Arc<Self>) {
        let runtime = Arc::clone(self);
        let shutdown = self.scope.token();
        let _guard = self.tokio.enter();
        self.scope.spawn(async move {
            tokio::select! {
                biased;
                _ = shutdown.cancelled() => {}
                _ = runtime.watch_clipboard() => {}
            }
        });
    }

    async fn watch_clipboard(&self) {
        let mut last = self.read_os_clipboard().unwrap_or_default();
        let mut quiet_polls = 0u32;
        let mut last_change = pasteboard_change_count();
        let mut last_image_at = std::time::Instant::now();
        loop {
            let delay = if quiet_polls >= 10 {
                CLIPBOARD_POLL_IDLE
            } else {
                CLIPBOARD_POLL_FAST
            };
            tokio::time::sleep(delay).await;
            if !self.hub.is_core_enabled("clipboard") {
                quiet_polls = quiet_polls.saturating_add(1);
                continue;
            }
            self.poll_clipboard_image(&mut last_change, &mut last_image_at);
            let Ok(text) = self.read_os_clipboard() else {
                quiet_polls = quiet_polls.saturating_add(1);
                continue;
            };
            if text.is_empty() || text == last {
                quiet_polls = quiet_polls.saturating_add(1);
                continue;
            }
            quiet_polls = 0;
            last = text.clone();
            if let Err(err) = self.engine.clipboard().record(&text, None) {
                eprintln!("spark: clipboard history: {err}");
            }
        }
    }

    fn current_summon_ctx(&self) -> SummonContext {
        lock_mutex(&self.summon_ctx).clone()
    }

    fn plugin_hotkey_cards(&self) -> Vec<PluginHotkeyCard> {
        lock_mutex(&self.plugin_hotkeys)
            .bindings()
            .iter()
            .map(map_hotkey_card)
            .collect()
    }

    fn begin_search(&self) -> u64 {
        let mut latest = lock_mutex(&self.latest);
        latest.generation = latest.generation.saturating_add(1);
        latest.generation
    }

    fn current_generation(&self) -> u64 {
        lock_mutex(&self.latest).generation
    }

    fn is_latest_generation(&self, generation: u64) -> bool {
        self.current_generation() == generation
    }

    async fn search_snapshot(&self, generation: u64, query: &str) -> SearchSnapshot {
        self.search_snapshot_with(generation, query, self.current_summon_ctx())
            .await
    }

    async fn search_snapshot_with(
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

    fn finish_buffer_search(&self, generation: u64, query: &str) -> SearchSnapshot {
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
        SearchSnapshot {
            stale: false,
            query: query.to_string(),
            trigger_kind: "buffer".to_string(),
            trigger_label: "Buffer".to_string(),
            trigger_keyword: parsed.keyword.to_string(),
            trigger_placeholder: "Filter buffered files".to_string(),
            items: items.into_iter().map(map_item).collect(),
            plugins: self.hub.list_cards(),
            status_hint: if count == 0 {
                "File buffer is empty".to_string()
            } else {
                format!("{count} buffered")
            },
            select_path: None,
            buffer_count: count,
        }
    }

    fn finish_search(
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

        let (trigger_kind, trigger_label, trigger_keyword, trigger_placeholder) =
            presented_trigger(query, response.trigger_badge);
        SearchSnapshot {
            stale: false,
            query: query.to_string(),
            trigger_kind,
            trigger_label,
            trigger_keyword,
            trigger_placeholder,
            items: response.items.into_iter().map(map_item).collect(),
            plugins: self.hub.list_cards(),
            status_hint: response.status_hint,
            select_path: None,
            buffer_count,
        }
    }

    fn poll_clipboard_image(
        &self,
        last_change: &mut Option<isize>,
        last_image_at: &mut std::time::Instant,
    ) {
        let change = pasteboard_change_count();
        if !clipboard_image_due(*last_change, change, last_image_at.elapsed()) {
            return;
        }
        *last_change = change;
        *last_image_at = std::time::Instant::now();
        self.ingest_clipboard_image();
    }

    fn ingest_clipboard_image(&self) {
        let Some((bytes, width, height)) = spark_core::ocr::read_clipboard_png() else {
            return;
        };
        let source = self.clipboard_source_name();
        let store = Arc::clone(self.engine.clipboard());
        match record_new_clipboard_image(&store, &bytes, width, height, source.as_deref()) {
            Ok(Some((id, path))) => {
                let cancel = self.scope.token().child_token();
                let store = Arc::clone(&store);
                self.scope.spawn(async move {
                    match spark_core::ocr::recognize_text_async(path, cancel).await {
                        Ok(text) if !text.trim().is_empty() => {
                            if let Err(err) = store.update_ocr_text(id, &text) {
                                eprintln!("spark: clipboard ocr: {err}");
                            }
                        }
                        Ok(_) => {}
                        Err(err) => eprintln!("spark: clipboard ocr: {err}"),
                    }
                });
            }
            Ok(None) => {}
            Err(err) => eprintln!("spark: clipboard image: {err}"),
        }
    }

    fn clipboard_source_name(&self) -> Option<String> {
        if let Some(app) = crate::window_focus::external_frontmost_app()
            && let Some(name) = app.name.filter(|name| !name.is_empty())
        {
            return Some(name);
        }
        lock_mutex(&self.clipboard_source_app).clone()
    }

    async fn execute_file_buffer(
        &self,
        query: &str,
        item_id: &str,
        action_id: &str,
        payload: &str,
    ) -> ActionFeedback {
        if action_id == "empty" {
            return ActionFeedback::toast("File buffer is empty");
        }
        if action_id == "no_match" {
            return ActionFeedback::toast("No buffered files match");
        }
        let outcome = match dispatch_buffer_action(&self.file_buffer, action_id, payload) {
            Ok(outcome) => outcome,
            Err(err) => return ActionFeedback::toast(format!("Buffer action failed: {err}")),
        };
        if let Some(text) = outcome.copy_text.as_deref()
            && let Err(err) = self.copy_text_inner(text)
        {
            return ActionFeedback::toast(format!("Copy failed: {err}"));
        }
        self.engine.record_activation(query, item_id);
        let toast = outcome.toast.unwrap_or_default();
        if parse_buffer_query(query).is_some() {
            let generation = self.begin_search();
            let search = self.finish_buffer_search(generation, query);
            ActionFeedback::refreshed(toast, search)
        } else {
            ActionFeedback::toast(toast)
        }
    }

    fn lookup(&self, id: &str) -> Option<(String, SearchItem)> {
        let latest = lock_mutex(&self.latest);
        let item = latest.items.iter().find(|item| item.id == id)?.clone();
        Some((latest.query.clone(), item))
    }

    async fn perform_activation(&self, id: &str) -> ActionFeedback {
        let Some((query, item)) = self.lookup(id) else {
            return ActionFeedback::toast("That result is no longer available");
        };
        let item_id = item.id.clone();
        self.execute_item_action(&query, &item_id, &item.primary_action, None)
            .await
    }

    async fn perform_secondary(&self, item_id: &str, slot: usize) -> ActionFeedback {
        let Some((query, item)) = self.lookup(item_id) else {
            return ActionFeedback::toast("That result is no longer available");
        };
        let Some(named) = item.secondary_actions.get(slot).cloned() else {
            return ActionFeedback::toast(String::new());
        };
        let named_id = named.id.clone();
        self.execute_item_action(&query, item_id, &named.action, Some(named_id.as_str()))
            .await
    }

    async fn perform_control(&self, item_id: &str, value: &str) -> ActionFeedback {
        let Some((query, item)) = self.lookup(item_id) else {
            return ActionFeedback::toast("That result is no longer available");
        };
        let Some(control) = item.control.clone() else {
            return ActionFeedback::toast(String::new());
        };
        let action = match control {
            ItemControl::Toggle { action, .. } => action,
            ItemControl::Choices { options, .. } => {
                let Some(choice) = options.into_iter().find(|choice| choice.value == value) else {
                    return ActionFeedback::toast("That option is no longer available");
                };
                choice.action
            }
        };
        self.execute_item_action(&query, item_id, &action, None)
            .await
    }

    async fn execute_item_action(
        &self,
        query: &str,
        item_id: &str,
        action: &ItemAction,
        named_id: Option<&str>,
    ) -> ActionFeedback {
        match action {
            ItemAction::OpenUrl { url } => {
                self.finish_external(query, item_id, self.open_url(url), "Opened")
            }
            ItemAction::OpenPath { path } => {
                self.finish_external(query, item_id, self.open_path(path), "Opened")
            }
            ItemAction::OpenWithApp { path, app } => {
                self.finish_external(query, item_id, open_with_app(app, path), "Opened")
            }
            ItemAction::RevealInFinder { path } => self.finish_external(
                query,
                item_id,
                self.reveal_path_inner(path),
                "Revealed in Finder",
            ),
            ItemAction::CopyText { text } => {
                self.finish_copy(query, item_id, text, &copy_toast(named_id, text, false))
            }
            ItemAction::CopyPath { path } => {
                self.finish_copy(query, item_id, path, &copy_toast(named_id, path, true))
            }
            ItemAction::PasteText { text } => self.paste_text(query, item_id, text).await,
            ItemAction::CompleteQuery { query: next } => self.complete_query(next.clone()).await,
            ItemAction::RunSystemCommand { command_id } => {
                match execute_system_command(command_id) {
                    Ok(toast) => {
                        self.engine.record_activation(query, item_id);
                        hide_launcher();
                        ActionFeedback::toast(toast)
                    }
                    Err(err) => ActionFeedback::toast(format!("Command failed: {err}")),
                }
            }
            ItemAction::ExecutePlugin {
                plugin_id,
                action_id,
                payload,
            } => {
                if plugin_id == file_buffer::FILE_BUFFER_PLUGIN_ID {
                    self.execute_file_buffer(query, item_id, action_id, payload)
                        .await
                } else if plugin_id == "snippets" && action_id == "fill" {
                    self.snippet_fill_feedback(payload)
                } else {
                    self.execute_plugin(query, item_id, plugin_id, action_id, payload)
                        .await
                }
            }
        }
    }

    fn finish_external(
        &self,
        query: &str,
        item_id: &str,
        result: anyhow::Result<()>,
        toast: &str,
    ) -> ActionFeedback {
        match result {
            Ok(()) => {
                self.engine.record_activation(query, item_id);
                hide_launcher();
                ActionFeedback::toast(toast)
            }
            Err(err) => ActionFeedback::toast(format!("{toast} failed: {err}")),
        }
    }

    fn finish_copy(&self, query: &str, item_id: &str, text: &str, toast: &str) -> ActionFeedback {
        match self.copy_text_inner(text) {
            Ok(()) => {
                self.engine.record_activation(query, item_id);
                ActionFeedback::toast(toast)
            }
            Err(err) => ActionFeedback::toast(format!("Copy failed: {err}")),
        }
    }

    async fn paste_text(&self, query: &str, item_id: &str, text: &str) -> ActionFeedback {
        if let Err(err) = self.copy_text_inner(text) {
            return ActionFeedback::toast(format!("Paste failed: {err}"));
        }
        self.engine.record_activation(query, item_id);
        hide_launcher();
        #[cfg(target_os = "macos")]
        {
            tokio::time::sleep(Duration::from_millis(160)).await;
            let _ = std::process::Command::new("/usr/bin/osascript")
                .arg("-e")
                .arg("tell application \"System Events\" to keystroke \"v\" using command down")
                .status();
            ActionFeedback::toast("Pasted")
        }
        #[cfg(not(target_os = "macos"))]
        {
            ActionFeedback::toast("Copied to clipboard")
        }
    }

    async fn complete_query(&self, next: String) -> ActionFeedback {
        let generation = self.begin_search();
        let search = self.search_snapshot(generation, &next).await;
        ActionFeedback::refreshed(String::new(), search)
    }

    fn snippet_fill_feedback(&self, id: &str) -> ActionFeedback {
        let Some(snippet) = self.hub.get_snippet(id) else {
            return ActionFeedback::toast("Snippet was not found");
        };
        if !spark_plugins_builtin::has_snippet_placeholders(&snippet.body) {
            return ActionFeedback::toast(format!("Snippet {} has no fields", snippet.name));
        }
        let fields = spark_plugins_builtin::parse_snippet_placeholders(&snippet.body)
            .into_iter()
            .take(6)
            .map(|field| SnippetFillField {
                index: field.index,
                label: field.label,
                value: field.default_value,
            })
            .collect();
        ActionFeedback {
            snippet_fill_id: snippet.id,
            snippet_fill_name: snippet.name,
            snippet_fill_body: snippet.body,
            snippet_fill_clipboard: self.read_os_clipboard().unwrap_or_default(),
            snippet_fill_fields: fields,
            ..ActionFeedback::toast(String::new())
        }
    }

    async fn execute_plugin(
        &self,
        query: &str,
        item_id: &str,
        plugin_id: &str,
        action_id: &str,
        payload: &str,
    ) -> ActionFeedback {
        let guard_focus = restarts_dock_or_finder(plugin_id, action_id, payload);
        if guard_focus {
            crate::window_focus::suppress_auto_hide_for(Duration::from_secs(2));
        }
        let executed = self
            .engine
            .execute_plugin_action(plugin_id, action_id, payload)
            .await;
        if guard_focus {
            refocus_launcher();
        }
        match executed {
            Ok(outcome) => self.finish_plugin_outcome(query, item_id, outcome).await,
            Err(err) => ActionFeedback::toast(format!("Plugin action failed: {err}")),
        }
    }

    async fn finish_plugin_outcome(
        &self,
        query: &str,
        item_id: &str,
        outcome: PluginActionOutcome,
    ) -> ActionFeedback {
        if let Some(text) = outcome.copy_text.as_deref()
            && let Err(err) = self.copy_text_inner(text)
        {
            return ActionFeedback::toast(format!("Copy failed: {err}"));
        }
        if let Some(url) = outcome.open_url.as_deref()
            && let Err(err) = self.open_url(url)
        {
            return ActionFeedback::toast(format!("Open failed: {err}"));
        }
        self.engine.record_activation(query, item_id);
        if outcome.close_launcher {
            hide_launcher();
        }
        if let Some(next) = outcome.replace_query {
            let mut feedback = self.complete_query(next).await;
            if let Some(toast) = outcome.toast {
                feedback.toast = toast;
            }
            return feedback;
        }
        if outcome.refresh_results {
            let generation = self.begin_search();
            let search = self.search_snapshot(generation, query).await;
            return ActionFeedback::refreshed(outcome.toast.unwrap_or_default(), search);
        }
        ActionFeedback::toast(outcome.toast.unwrap_or_default())
    }

    fn open_url(&self, url: &str) -> anyhow::Result<()> {
        let opener = lock_mutex(&self.opener);
        opener.open_url(url)?;
        Ok(())
    }

    fn open_path(&self, path: &str) -> anyhow::Result<()> {
        let opener = lock_mutex(&self.opener);
        opener.open_path(Path::new(path))?;
        Ok(())
    }

    fn reveal_path_inner(&self, path: &str) -> anyhow::Result<()> {
        let opener = lock_mutex(&self.opener);
        opener.reveal_path(Path::new(path))?;
        Ok(())
    }

    fn copy_text_inner(&self, text: &str) -> anyhow::Result<()> {
        {
            let guard = lock_mutex(&self.clipboard_io);
            let Some(clipboard) = guard.as_ref() else {
                anyhow::bail!("clipboard is unavailable");
            };
            clipboard.write_text(text)?;
        }
        if self.hub.is_core_enabled("clipboard") {
            let _ = self.engine.clipboard().record(text, Some("Spark"));
        }
        Ok(())
    }

    fn read_os_clipboard(&self) -> anyhow::Result<String> {
        let clipboard = lock_mutex(&self.clipboard_io);
        let Some(clipboard) = clipboard.as_ref() else {
            anyhow::bail!("clipboard is unavailable");
        };
        Ok(clipboard.read_text()?)
    }

    fn hotkey_view(&self) -> HotkeyView {
        self.with_hotkeys(|manager| view_from_status(manager.inspect_status()))
    }

    fn with_hotkeys<T>(&self, operation: impl FnOnce(&mut HotkeySetupManager) -> T) -> T {
        let mut manager = lock_mutex(&self.hotkeys);
        operation(&mut manager)
    }
}

impl Drop for SparkRuntime {
    fn drop(&mut self) {
        self.scope.cancel();
    }
}

enum PendingSummon {
    Trigger(String),
    Context(tokio::task::JoinHandle<SummonContext>),
    ActiveContext(tokio::task::JoinHandle<Option<ActiveContext>>),
    Empty,
}

struct PendingBrowserProbe {
    epoch: u64,
    bundle_id: Option<String>,
    cancel: CancellationToken,
    handle: tokio::task::JoinHandle<Option<spark_plugins_builtin::ActiveBrowserTab>>,
}

impl PendingBrowserProbe {
    fn abort(self) {
        self.cancel.cancel();
        self.handle.abort();
    }
}

struct ResolvedBrowserProbe {
    epoch: u64,
    bundle_id: Option<String>,
    tab: Option<spark_plugins_builtin::ActiveBrowserTab>,
}

struct BrowserSummonTarget {
    bundle_id: Option<String>,
    app_name: Option<String>,
}

impl PendingSummon {
    fn abort(self) {
        match self {
            Self::Context(handle) => handle.abort(),
            Self::ActiveContext(handle) => handle.abort(),
            Self::Trigger(_) | Self::Empty => {}
        }
    }
}

enum ResolvedSummon {
    Trigger(String),
    Context(SummonContext),
    Active(ActiveContext),
    Empty,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PlainSummonPlan {
    ActiveContext,
    Context,
    Empty,
}

struct ActiveNavigation {
    directory: Option<PathBuf>,
    selected_files: Vec<PathBuf>,
    query: String,
    select_path: Option<String>,
}

fn active_context_navigation(ctx: &ActiveContext) -> ActiveNavigation {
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

fn plan_plain_summon(app: &FrontmostAppRef, files_enabled: bool) -> PlainSummonPlan {
    let registry = ContextProviderRegistry::with_defaults();
    let matched = registry.matching_provider_id(app).is_some()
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
fn frontmost_app_ref(app: Option<&crate::window_focus::FrontmostApp>) -> FrontmostAppRef {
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

fn remember_external_frontmost(
    runtime: &SparkRuntime,
    app: Option<&crate::window_focus::FrontmostApp>,
) {
    let Some(app) = app else {
        runtime.hub.set_menu_bar_target(None, None);
        runtime.hub.set_window_manager_target(None);
        return;
    };
    if let Some(name) = app.name.clone().filter(|name| !name.is_empty()) {
        *lock_mutex(&runtime.clipboard_source_app) = Some(name);
    }
    runtime
        .hub
        .set_menu_bar_target(Some(app.pid), app.name.clone());
    runtime.hub.set_window_manager_target(Some(app.pid));
}

fn queue_plain_summon(runtime: &SparkRuntime, app: &FrontmostAppRef, files_enabled: bool) {
    // Finder, terminals, and editors keep the active-context probe. Every other app, including
    // browsers, keeps the 80ms text-field probe. The browser-tab probe is queued separately.
    let pending = match plan_plain_summon(app, files_enabled) {
        PlainSummonPlan::ActiveContext => {
            PendingSummon::ActiveContext(spawn_active_context_probe(&runtime.tokio, app.clone()))
        }
        PlainSummonPlan::Context => PendingSummon::Context(spawn_context_probe(&runtime.tokio)),
        PlainSummonPlan::Empty => PendingSummon::Empty,
    };
    replace_pending(runtime, pending);
}

fn browser_summon_target(
    app: Option<&crate::window_focus::FrontmostApp>,
) -> Option<BrowserSummonTarget> {
    let app = app?;
    let bundle_id = app.bundle_id.clone();
    let app_name = app.name.clone();
    spark_plugins_builtin::is_supported_browser(bundle_id.as_deref(), app_name.as_deref())
        .then_some(BrowserSummonTarget {
            bundle_id,
            app_name,
        })
}

/// Supported browsers start a bounded active-tab read. Anything else drops the previous tab
/// immediately so a Finder, terminal, or editor summon cannot keep a stale URL.
fn queue_browser_context(runtime: &SparkRuntime, app: Option<&crate::window_focus::FrontmostApp>) {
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
            spark_plugins_builtin::probe_active_tab_for_app(
                bundle_id.as_deref(),
                app_name.as_deref(),
            )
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

fn invalidate_browser_probe(runtime: &SparkRuntime) {
    let _ = runtime.browser_probe_epoch.fetch_add(1, Ordering::SeqCst);
    if let Some(probe) = lock_mutex(&runtime.pending_browser).take() {
        probe.abort();
    }
}

async fn resolve_browser_probe(probe: Option<PendingBrowserProbe>) -> Option<ResolvedBrowserProbe> {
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

fn apply_browser_probe(runtime: &SparkRuntime, probe: Option<ResolvedBrowserProbe>) {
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

fn spawn_active_context_probe(
    runtime: &tokio::runtime::Runtime,
    app: FrontmostAppRef,
) -> tokio::task::JoinHandle<Option<ActiveContext>> {
    runtime.spawn(async move {
        let registry = Arc::new(ContextProviderRegistry::with_defaults());
        registry.probe_async(app, Duration::from_millis(320)).await
    })
}

fn spawn_context_probe(
    runtime: &tokio::runtime::Runtime,
) -> tokio::task::JoinHandle<SummonContext> {
    runtime.spawn(detect_summon_context())
}

fn replace_pending(runtime: &SparkRuntime, next: PendingSummon) {
    if let Some(previous) = lock_mutex(&runtime.pending_summon).replace(next) {
        previous.abort();
    }
}

fn emit_summon_refresh() {
    if let Some(handle) = APP_HANDLE.get() {
        let _ = handle.emit_plugin_event("spark-host", "refresh-summon", "");
    }
}

pub(crate) fn cancel_runtime() {
    install().scope.cancel();
}

async fn resolve_pending(pending: Option<PendingSummon>) -> ResolvedSummon {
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

fn expand_browse_path(raw: &str) -> PathBuf {
    if raw == "~" || raw == "~/" {
        return dirs::home_dir().unwrap_or_else(|| PathBuf::from("~"));
    }
    if let Some(rest) = raw.strip_prefix("~/")
        && let Some(home) = dirs::home_dir()
    {
        return home.join(rest);
    }
    PathBuf::from(raw)
}

/// Directory a `/` or `~` browse is listing, when that directory exists on disk.
fn resolved_grep_directory(query: &str) -> Option<PathBuf> {
    let trimmed = query.trim();
    if trimmed.is_empty() || !spark_core::files::is_path_browse_query(trimmed) {
        return None;
    }
    let expanded = expand_browse_path(trimmed);
    if trimmed == "~"
        || trimmed == "~/"
        || trimmed == "/"
        || trimmed.ends_with('/')
        || expanded.is_dir()
    {
        return expanded.is_dir().then_some(expanded);
    }
    let parent = expanded.parent()?;
    parent.is_dir().then(|| parent.to_path_buf())
}

fn sync_active_browse_context(hub: &PluginHub, query: &str) {
    let Some(dir) = resolved_grep_directory(query) else {
        return;
    };
    hub.set_active_context(Some(dir.clone()), selected_files_for_browse(query, &dir));
}

fn selected_files_for_browse(query: &str, dir: &Path) -> Vec<PathBuf> {
    let trimmed = query.trim();
    if trimmed == "~" || trimmed == "~/" || trimmed == "/" || trimmed.ends_with('/') {
        return Vec::new();
    }
    let expanded = expand_browse_path(trimmed);
    if expanded.is_file() && expanded.parent().is_some_and(|parent| parent == dir) {
        vec![expanded]
    } else {
        Vec::new()
    }
}

fn directory_browse_query(path: &Path) -> String {
    let shortened = spark_core::files::shorten_home_path(&path.to_string_lossy());
    if shortened == "/" {
        return "/".to_string();
    }
    if shortened == "~" {
        return "~/".to_string();
    }
    if shortened.ends_with('/') {
        shortened
    } else {
        format!("{shortened}/")
    }
}

#[cfg(test)]
fn isolate_test_runtime_dirs() {
    use std::sync::Once;
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let root = std::env::temp_dir().join(format!("spark-test-runtime-{}", std::process::id()));
        let _ = std::fs::create_dir_all(root.join("config"));
        let _ = std::fs::create_dir_all(root.join("data"));
        unsafe {
            std::env::set_var("SPARK_CONFIG_DIR", root.join("config"));
            std::env::set_var("SPARK_DATA_DIR", root.join("data"));
        }
    });
}

#[cfg(test)]
pub(crate) fn launcher_test_guard() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: Mutex<()> = Mutex::new(());
    LOCK.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

#[cfg(test)]
pub(crate) fn stage_plain_summon_for_test() {
    let runtime = install();
    replace_pending(&runtime, PendingSummon::Empty);
}

#[cfg(test)]
pub(crate) fn stage_explicit_summon_for_test(trigger: &str) {
    let runtime = install();
    replace_pending(&runtime, PendingSummon::Trigger(trigger.to_string()));
}

fn lock_mutex<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().expect("spark mutex poisoned")
}

fn view_from_status(status: SpotlightConflictStatus) -> HotkeyView {
    let wants_cmd_space = status.active_hotkey.eq_ignore_ascii_case("Cmd+Space");
    HotkeyView {
        spotlight_conflict: status.input_source_conflict
            || (wants_cmd_space && status.macos_spotlight_enabled),
        spotlight_disabled_by_spark: status.spotlight_disabled_by_spark,
        hotkey_guidance: status.guidance,
        show_onboarding: status.needs_onboarding,
        active_hotkey: status.active_hotkey,
    }
}

fn presented_trigger(query: &str, badge: Option<TriggerBadge>) -> (String, String, String, String) {
    let fields = trigger_fields(badge);
    if fields.0 != "none" {
        return fields;
    }
    bare_keyword_trigger(query).unwrap_or(fields)
}

fn bare_keyword_trigger(query: &str) -> Option<(String, String, String, String)> {
    let keyword = query.split_whitespace().next()?;
    let kind = ui_kind_for_keyword(&keyword.to_ascii_lowercase())?;
    let label = ui_trigger_label(&kind, String::new());
    let placeholder = keyword_placeholder(&kind);
    Some((kind, label, keyword.to_string(), placeholder))
}

fn ui_kind_for_keyword(keyword: &str) -> Option<String> {
    let kind = match keyword {
        "b64" | "hash" => "hash",
        "zip" => "archive",
        "top" => "top",
        "port" => "port",
        "tab" => "tabs",
        "qr" => "qr",
        "dk" => "docker",
        "k8s" => "k8s",
        "ssh" => "ssh",
        "crate" => "crates",
        "npm" => "npm",
        "clip" => "clip",
        "otp" => "otp",
        "jwt" => "jwt",
        "img" => "image",
        "pdf" => "pdf",
        "ocr" => "ocr",
        _ => return None,
    };
    Some(kind.to_string())
}

fn keyword_placeholder(kind: &str) -> String {
    match kind {
        "hash" => "Text, file path, checksum, or Base64",
        "archive" => "Compress the selection, or extract a .zip",
        "top" => "Filter processes, or type cpu / mem",
        "port" => "Filter by port number (e.g. 3000) or process name",
        "tabs" => "Search open browser tabs by title or URL",
        "qr" => "Enter URL or text (empty uses active browser tab URL)",
        "docker" => "Containers, or `img <name>` to search & run images",
        "k8s" => "Pods, `ctx` contexts, `ns` namespaces, or `pf` port-forward",
        "ssh" => "Search SSH hosts by alias, IP, or user",
        "crates" => "Search crates.io (or empty to check Cargo.toml updates)",
        "npm" => "Search npm packages (or empty to check package.json updates)",
        "clip" => "Clean URL or clip active tab as Markdown",
        "otp" => "Search 2FA codes, otp add <uri>, pw 24, or key ed25519",
        "jwt" => "Paste a JWT (eyJ...) or select a .pem/.crt/.cer file",
        "image" => "Scan document, convert PNG/JPG/WebP, strip EXIF, or merge to PDF",
        "pdf" => "Merge selected PDFs, extract text/OCR, or export pages as PNG",
        "ocr" => "Capture screen OCR, scan QR code from screen/clipboard/image",
        _ => return default_placeholder(),
    }
    .to_string()
}

fn trigger_fields(badge: Option<TriggerBadge>) -> (String, String, String, String) {
    match badge {
        Some(badge) => {
            let kind = resolve_ui_trigger_kind(&badge);
            let label = ui_trigger_label(&kind, badge.label);
            let placeholder = if badge.placeholder.is_empty() {
                default_placeholder()
            } else {
                badge.placeholder
            };
            (kind, label, badge.keyword, placeholder)
        }
        None => (
            "none".to_string(),
            String::new(),
            String::new(),
            default_placeholder(),
        ),
    }
}

fn resolve_ui_trigger_kind(badge: &TriggerBadge) -> String {
    let kw = badge.keyword.to_ascii_lowercase();
    match kw.as_str() {
        "gpt" | "ai" | "claude" | "grok" | "gemini" | "pplx" => "ai".to_string(),
        "em" => "emoji".to_string(),
        "dev" => "devtools".to_string(),
        "tr" => "translate".to_string(),
        "bm" => "bookmarks".to_string(),
        "bw" => "bitwarden".to_string(),
        "ts" => "tailscale".to_string(),
        "kill" => "kill".to_string(),
        "snip" => "snippets".to_string(),
        "bh" => "history".to_string(),
        "code" => "code".to_string(),
        "sys" => "system".to_string(),
        "case" => "case".to_string(),
        "color" => "color".to_string(),
        "rg" => "rg".to_string(),
        "gh" => "github".to_string(),
        "ql" => "quicklink".to_string(),
        "win" => "windows".to_string(),
        "menu" => "menu".to_string(),
        "wm" => "window".to_string(),
        "buf" => "buffer".to_string(),
        "hash" | "b64" => "hash".to_string(),
        "zip" => "archive".to_string(),
        "top" => "top".to_string(),
        "port" => "port".to_string(),
        "tab" => "tabs".to_string(),
        "qr" => "qr".to_string(),
        "dk" => "docker".to_string(),
        "k8s" => "k8s".to_string(),
        "ssh" => "ssh".to_string(),
        "crate" => "crates".to_string(),
        "npm" => "npm".to_string(),
        "clip" => "clip".to_string(),
        "otp" => "otp".to_string(),
        "jwt" => "jwt".to_string(),
        "img" => "image".to_string(),
        "pdf" => "pdf".to_string(),
        "ocr" => "ocr".to_string(),
        _ => badge.kind.as_str().to_string(),
    }
}

fn ui_trigger_label(kind: &str, fallback: String) -> String {
    match kind {
        "quicklink" => "Quicklink".to_string(),
        "windows" => "Windows".to_string(),
        "menu" => "Menu Bar".to_string(),
        "window" => "Window".to_string(),
        "buffer" => "Buffer".to_string(),
        "hash" => "Hash".to_string(),
        "archive" => "Archive".to_string(),
        "top" => "Processes".to_string(),
        "port" => "Ports".to_string(),
        "tabs" => "Tabs".to_string(),
        "qr" => "QR Code".to_string(),
        "docker" => "Docker".to_string(),
        "k8s" => "Kubernetes".to_string(),
        "ssh" => "SSH".to_string(),
        "crates" => "Crates".to_string(),
        "npm" => "npm".to_string(),
        "clip" => "Clipper".to_string(),
        "otp" => "2FA / Secrets".to_string(),
        "jwt" => "JWT / Cert".to_string(),
        "image" => "Image & Scan".to_string(),
        "pdf" => "PDF".to_string(),
        "ocr" => "OCR & QR".to_string(),
        _ => fallback,
    }
}

fn default_placeholder() -> String {
    "Search apps, files, math, or gg · ddg · gpt · gh · cb · /".to_string()
}

fn action_type(action: &ItemAction) -> &'static str {
    match action {
        ItemAction::OpenUrl { .. } => "open_url",
        ItemAction::OpenPath { .. } => "open_path",
        ItemAction::OpenWithApp { .. } => "open_with_app",
        ItemAction::RevealInFinder { .. } => "reveal",
        ItemAction::CopyText { .. } => "copy_text",
        ItemAction::CopyPath { .. } => "copy_path",
        ItemAction::PasteText { .. } => "paste_text",
        ItemAction::CompleteQuery { .. } => "complete_query",
        ItemAction::RunSystemCommand { .. } => "run_system",
        ItemAction::ExecutePlugin { .. } => "execute_plugin",
    }
}

fn copy_toast(named_id: Option<&str>, text: &str, path_style: bool) -> String {
    match named_id {
        Some("copy-path") => format!("Copied path: {text}"),
        Some("copy-absolute-path") => format!("Copied absolute path: {text}"),
        Some("copy-name") => format!("Copied filename: {text}"),
        _ if path_style => format!("Copied path: {text}"),
        _ => "Copied".to_string(),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct OpenWithArgv {
    program: String,
    args: Vec<String>,
}

fn open_with_app_argv(app: &str, path: &str) -> OpenWithArgv {
    let app = app.trim();
    let path = path.trim();
    #[cfg(target_os = "macos")]
    {
        let bundle = std::path::Path::new(app)
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("app"));
        if !app.contains('/') || bundle {
            return OpenWithArgv {
                program: "/usr/bin/open".to_string(),
                args: vec![
                    "-a".to_string(),
                    app.to_string(),
                    "--".to_string(),
                    path.to_string(),
                ],
            };
        }
    }
    OpenWithArgv {
        program: app.to_string(),
        args: vec![path.to_string()],
    }
}

fn open_with_app(app: &str, path: &str) -> anyhow::Result<()> {
    let argv = open_with_app_argv(app, path);
    if argv.program.is_empty() || argv.args.iter().any(|arg| arg.is_empty()) {
        anyhow::bail!("missing app or path");
    }
    let status = std::process::Command::new(&argv.program)
        .args(&argv.args)
        .status()
        .with_context(|| format!("launch {}", argv.program))?;
    if status.success() {
        Ok(())
    } else {
        anyhow::bail!("open exited with {status}");
    }
}

fn restarts_dock_or_finder(plugin_id: &str, action_id: &str, payload: &str) -> bool {
    plugin_id == "os-system"
        && (payload.starts_with("dock")
            || payload.starts_with("finder")
            || action_id.starts_with("direct:dock")
            || action_id.starts_with("direct:finder"))
}

fn refocus_launcher() {
    if let Some(handle) = APP_HANDLE.get() {
        let _ = handle.window(WindowCommand::Focus);
    }
}

fn secondary_tooltip(label: &str, slot: usize, shortcut: &str) -> String {
    let alt = format!("⌥{}", slot + 1);
    let shortcut = shortcut.trim();
    if shortcut.is_empty() {
        format!("{label} · {alt}")
    } else {
        format!("{label} · {alt} · {shortcut}")
    }
}

fn map_secondary_actions(actions: &[spark_core::NamedAction]) -> Vec<SecondaryActionSnapshot> {
    actions
        .iter()
        .take(5)
        .enumerate()
        .map(|(slot, action)| {
            let icon_key = action.icon_key.clone().unwrap_or_default();
            SecondaryActionSnapshot {
                id: action.id.clone(),
                label: action.label.clone(),
                shortcut_hint: action.shortcut_hint.clone(),
                icon_path: crate::app_icons::resolve_action_icon_path(&icon_key),
                tooltip: secondary_tooltip(&action.label, slot, &action.shortcut_hint),
                icon_key,
            }
        })
        .collect()
}

fn map_control(control: Option<ItemControl>) -> (String, bool, String, Vec<ControlChoiceSnapshot>) {
    match control {
        Some(ItemControl::Toggle { checked, .. }) => {
            ("toggle".to_string(), checked, String::new(), Vec::new())
        }
        Some(ItemControl::Choices { selected, options }) => {
            let mapped = options
                .into_iter()
                .map(|choice| ControlChoiceSnapshot {
                    value: choice.value,
                    label: choice.label,
                })
                .collect();
            ("choices".to_string(), false, selected, mapped)
        }
        None => (String::new(), false, String::new(), Vec::new()),
    }
}

fn action_is_reveal(action: &ItemAction) -> bool {
    matches!(action, ItemAction::RevealInFinder { .. })
}

fn action_is_copy_path(action: &ItemAction) -> bool {
    matches!(action, ItemAction::CopyPath { .. })
}

fn map_item(item: SearchItem) -> SnapshotItem {
    let kind = item.kind.as_str().to_string();
    let icon_key = if item.icon_key.is_empty() {
        kind.clone()
    } else {
        item.icon_key
    };
    let path = item.path.unwrap_or_default();
    let icon_path = if kind == "app" || path.to_ascii_lowercase().ends_with(".app") {
        crate::app_icons::cached_app_icon(&path)
    } else {
        String::new()
    };
    let can_reveal = action_is_reveal(&item.primary_action)
        || item
            .secondary_actions
            .iter()
            .any(|action| action_is_reveal(&action.action));
    let can_copy_path = action_is_copy_path(&item.primary_action)
        || item
            .secondary_actions
            .iter()
            .any(|action| action_is_copy_path(&action.action));
    let (control_kind, control_checked, control_value, control_options) = map_control(item.control);
    SnapshotItem {
        id: item.id,
        title: item.title,
        subtitle: item.subtitle,
        kind,
        icon_key,
        icon_path,
        badge: item.badge.unwrap_or_default(),
        path,
        preview_text: item.preview_text.unwrap_or_default(),
        autocomplete: item.autocomplete.unwrap_or_default(),
        primary_action: action_type(&item.primary_action).to_string(),
        can_reveal,
        can_copy_path,
        secondary_actions: map_secondary_actions(&item.secondary_actions),
        control_kind,
        control_checked,
        control_value,
        control_options,
    }
}

fn map_browser_source(card: spark_plugins_builtin::BrowserSourceCard) -> BrowserSourceCard {
    BrowserSourceCard {
        id: card.id,
        name: card.name,
        enabled: card.enabled,
    }
}

fn map_snippet(entry: spark_plugins_builtin::SnippetEntry) -> SnippetCard {
    SnippetCard {
        id: entry.id,
        name: entry.name,
        keywords: entry.keywords,
        body: entry.body,
    }
}

fn map_hotkey_card(binding: &PluginHotkeyBinding) -> PluginHotkeyCard {
    PluginHotkeyCard {
        plugin_id: binding.plugin_id.clone(),
        label: binding.label.clone(),
        trigger: binding.trigger.clone(),
        shortcut: binding.shortcut.clone(),
        enabled: binding.enabled,
    }
}

fn github_plugin_id(host: &WasmPluginHost) -> String {
    host.loaded_manifests()
        .into_iter()
        .find(|manifest| {
            manifest.trigger.eq_ignore_ascii_case("gh")
                || manifest.id.to_ascii_lowercase().contains("github")
                || manifest.name.to_ascii_lowercase().contains("github")
        })
        .map(|manifest| manifest.id)
        .unwrap_or_else(|| "github".to_string())
}

const PREFERENCES_FILE: &str = "preferences.json";

/// `vim_mode` in `<config_dir>/preferences.json`. Missing file or key defaults to on.
pub fn load_vim_mode() -> bool {
    #[cfg(test)]
    isolate_test_runtime_dirs();
    let path = spark_config_dir().join(PREFERENCES_FILE);
    let Ok(bytes) = std::fs::read(&path) else {
        return true;
    };
    let Ok(value) = serde_json::from_slice::<serde_json::Value>(&bytes) else {
        return true;
    };
    value
        .get("vim_mode")
        .and_then(|flag| flag.as_bool())
        .unwrap_or(true)
}

pub fn save_vim_mode(enabled: bool) -> anyhow::Result<()> {
    #[cfg(test)]
    isolate_test_runtime_dirs();
    let dir = spark_config_dir();
    std::fs::create_dir_all(&dir).context("create spark config dir")?;
    let path = dir.join(PREFERENCES_FILE);
    let mut value = std::fs::read(&path)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
        .filter(|value| value.is_object())
        .unwrap_or_else(|| serde_json::json!({}));
    value["vim_mode"] = serde_json::Value::Bool(enabled);
    let bytes = serde_json::to_vec_pretty(&value).context("encode preferences.json")?;
    std::fs::write(&path, bytes).context("write preferences.json")?;
    Ok(())
}

fn spark_config_dir() -> PathBuf {
    if let Ok(override_dir) = std::env::var("SPARK_CONFIG_DIR")
        && !override_dir.trim().is_empty()
    {
        return PathBuf::from(override_dir);
    }
    dirs::config_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("spark")
}

fn spark_data_dir() -> PathBuf {
    if let Ok(override_dir) = std::env::var("SPARK_DATA_DIR")
        && !override_dir.trim().is_empty()
    {
        return PathBuf::from(override_dir);
    }
    dirs::data_dir()
        .unwrap_or_else(spark_config_dir)
        .join("spark")
}

pub fn plugin_directories() -> Vec<PathBuf> {
    let home_plugins = dirs::home_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join(".config")
        .join("spark")
        .join("plugins");
    let app_support_plugins = spark_data_dir().join("plugins");
    let config_plugins = spark_config_dir().join("plugins");
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let mut directories = vec![
        home_plugins,
        config_plugins,
        app_support_plugins,
        manifest_dir.join("plugins"),
    ];
    if let Ok(exe) = std::env::current_exe()
        && let Some(exe_dir) = exe.parent()
    {
        directories.push(exe_dir.join("plugins"));
        if let Some(contents_dir) = exe_dir.parent() {
            directories.push(contents_dir.join("Resources").join("plugins"));
        }
    }
    let mut seen = std::collections::BTreeSet::new();
    directories.retain(|directory| {
        if !directory.is_dir() && !directory.starts_with(&manifest_dir) {
            let _ = std::fs::create_dir_all(directory);
        }
        if !directory.is_dir() {
            return false;
        }
        let key = std::fs::canonicalize(directory)
            .unwrap_or_else(|_| directory.clone())
            .to_string_lossy()
            .to_string();
        seen.insert(key)
    });
    directories
}

struct BufferQuery<'a> {
    keyword: &'a str,
    filter: &'a str,
}

fn parse_buffer_query(query: &str) -> Option<BufferQuery<'_>> {
    let trimmed = query.trim_start();
    if trimmed.is_empty() {
        return None;
    }
    let (head, rest) = trimmed
        .split_once(char::is_whitespace)
        .unwrap_or((trimmed, ""));
    if !head.eq_ignore_ascii_case("buf") {
        return None;
    }
    Some(BufferQuery {
        keyword: head,
        filter: rest.trim(),
    })
}

fn buffer_toggle_toast(change: BufferToggle) -> String {
    match change {
        BufferToggle::Added(count) => format!("Added to buffer ({count} files)"),
        BufferToggle::Removed(count) => format!("Removed from buffer ({count} files)"),
        BufferToggle::Full(count) => format!("Buffer full ({count} files)"),
    }
}

fn buffer_result_items(buffer: &FileBuffer, filter: &str, vscode: bool) -> Vec<SearchItem> {
    buffer.prune_missing();
    if buffer.is_empty() {
        return vec![buffer_notice_item(
            "empty",
            "File buffer is empty",
            "Select a file or folder and press Cmd+Shift+B",
        )];
    }
    let mut items = buffer.batch_items(None, vscode);
    let filter = filter.trim();
    if !filter.is_empty() {
        let needle = filter.to_ascii_lowercase();
        items.retain(|item| {
            item.title.to_ascii_lowercase().contains(&needle)
                || item.subtitle.to_ascii_lowercase().contains(&needle)
        });
        if items.is_empty() {
            return vec![buffer_notice_item(
                "no_match",
                "No buffered files match",
                filter,
            )];
        }
    }
    items
}

fn buffer_notice_item(action_id: &str, title: &str, subtitle: &str) -> SearchItem {
    SearchItem {
        id: format!("{}:{action_id}", file_buffer::FILE_BUFFER_PLUGIN_ID),
        title: title.to_string(),
        subtitle: subtitle.to_string(),
        kind: ItemKind::Plugin,
        icon_key: "folder".to_string(),
        path: None,
        preview_text: Some(subtitle.to_string()),
        badge: Some("Buffer".to_string()),
        autocomplete: None,
        score: 0,
        primary_action: ItemAction::ExecutePlugin {
            plugin_id: file_buffer::FILE_BUFFER_PLUGIN_ID.to_string(),
            action_id: action_id.to_string(),
            payload: String::new(),
        },
        secondary_actions: Vec::new(),
        control: None,
    }
}

fn vscode_available() -> bool {
    [
        "/Applications/Visual Studio Code.app",
        "/Applications/Visual Studio Code - Insiders.app",
    ]
    .iter()
    .any(|path| Path::new(path).is_dir())
}

fn dispatch_buffer_action(
    buffer: &Mutex<FileBuffer>,
    action_id: &str,
    payload: &str,
) -> anyhow::Result<file_buffer::BatchOutcome> {
    let action = file_buffer::parse_batch_action(action_id, payload)?;
    let guard = lock_mutex(buffer);
    guard.prune_missing();
    let paths = guard.paths();
    let outcome = file_buffer::execute_batch_action(&paths, action)?;
    if outcome.should_clear_buffer {
        guard.clear();
    }
    Ok(outcome)
}

fn record_new_clipboard_image(
    store: &ClipboardStore,
    png_bytes: &[u8],
    width: u32,
    height: u32,
    source_app: Option<&str>,
) -> anyhow::Result<Option<(i64, PathBuf)>> {
    let before = store.count()?;
    let Some(id) = store.record_image(png_bytes, width, height, source_app, None)? else {
        return Ok(None);
    };
    if store.count()? <= before {
        return Ok(None);
    }
    let needle = format!("clipboard:{id}");
    let path = store
        .search("", 1_000)?
        .into_iter()
        .find(|item| item.id == needle)
        .and_then(|item| item.path)
        .filter(|path| !path.is_empty())
        .map(PathBuf::from);
    Ok(path.map(|path| (id, path)))
}

fn pasteboard_image_changed(previous: Option<isize>, current: Option<isize>) -> bool {
    match current {
        Some(next) => previous != Some(next),
        None => false,
    }
}

/// macOS reads images only when the pasteboard change count moves. Linux and Windows have no
/// change count, so the watcher polls on a calm cadence and `ClipboardStore::record_image`
/// drops duplicate PNG bytes by SHA-256.
fn clipboard_image_due(
    previous: Option<isize>,
    current: Option<isize>,
    since_last: Duration,
) -> bool {
    if pasteboard_image_changed(previous, current) {
        return true;
    }
    !cfg!(target_os = "macos") && since_last >= CLIPBOARD_IMAGE_FALLBACK
}

fn pasteboard_change_count() -> Option<isize> {
    #[cfg(target_os = "macos")]
    {
        macos_pasteboard::change_count()
    }
    #[cfg(not(target_os = "macos"))]
    {
        None
    }
}

#[cfg(target_os = "macos")]
mod macos_pasteboard {
    use std::ffi::{c_char, c_void};

    #[link(name = "objc", kind = "dylib")]
    unsafe extern "C" {
        fn objc_getClass(name: *const c_char) -> *mut c_void;
        fn sel_registerName(name: *const c_char) -> *const c_void;
        fn objc_msgSend();
        fn objc_autoreleasePoolPush() -> *mut c_void;
        fn objc_autoreleasePoolPop(pool: *mut c_void);
    }

    #[link(name = "System", kind = "dylib")]
    unsafe extern "C" {
        fn pthread_main_np() -> i32;
        #[cfg_attr(test, allow(dead_code))]
        static _dispatch_main_q: c_void;
        #[cfg_attr(test, allow(dead_code))]
        fn dispatch_sync_f(
            queue: *mut c_void,
            context: *mut c_void,
            work: unsafe extern "C" fn(*mut c_void),
        );
    }

    pub(super) fn change_count() -> Option<isize> {
        unsafe {
            if pthread_main_np() != 0 {
                return read_change_count();
            }
        }
        #[cfg(test)]
        {
            None
        }
        #[cfg(not(test))]
        unsafe {
            let mut slot: Option<isize> = None;
            let queue: *mut c_void = std::ptr::addr_of!(_dispatch_main_q).cast_mut().cast();
            dispatch_sync_f(queue, (&mut slot as *mut Option<isize>).cast(), on_main);
            slot
        }
    }

    #[cfg(not(test))]
    unsafe extern "C" fn on_main(context: *mut c_void) {
        if context.is_null() {
            return;
        }
        unsafe {
            let slot = &mut *context.cast::<Option<isize>>();
            *slot = read_change_count();
        }
    }

    fn read_change_count() -> Option<isize> {
        unsafe {
            let pool = objc_autoreleasePoolPush();
            let count = read_change_count_in_pool();
            if !pool.is_null() {
                objc_autoreleasePoolPop(pool);
            }
            count
        }
    }

    unsafe fn read_change_count_in_pool() -> Option<isize> {
        unsafe {
            let class = objc_getClass(c"NSPasteboard".as_ptr());
            if class.is_null() {
                return None;
            }
            let pasteboard = send0(class, sel(c"generalPasteboard"));
            if pasteboard.is_null() {
                return None;
            }
            Some(send0_isize(pasteboard, sel(c"changeCount")))
        }
    }

    fn sel(name: &std::ffi::CStr) -> *const c_void {
        unsafe { sel_registerName(name.as_ptr()) }
    }

    unsafe fn send0(recv: *mut c_void, selector: *const c_void) -> *mut c_void {
        unsafe {
            type Msg = unsafe extern "C" fn(*mut c_void, *const c_void) -> *mut c_void;
            let msg: Msg = std::mem::transmute(objc_msgSend as *const ());
            msg(recv, selector)
        }
    }

    unsafe fn send0_isize(recv: *mut c_void, selector: *const c_void) -> isize {
        unsafe {
            type Msg = unsafe extern "C" fn(*mut c_void, *const c_void) -> isize;
            let msg: Msg = std::mem::transmute(objc_msgSend as *const ());
            msg(recv, selector)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use spark_core::{ControlChoice, ItemControl, ItemKind, NamedAction, PluginActionOutcome};

    fn item(
        kind: ItemKind,
        primary: ItemAction,
        secondary: Vec<NamedAction>,
        path: Option<&str>,
    ) -> SearchItem {
        SearchItem {
            id: "id".to_string(),
            title: "Title".to_string(),
            subtitle: "Subtitle".to_string(),
            kind,
            icon_key: kind.as_str().to_string(),
            path: path.map(str::to_string),
            preview_text: None,
            badge: None,
            autocomplete: None,
            score: 1,
            primary_action: primary,
            secondary_actions: secondary,
            control: None,
        }
    }

    #[test]
    fn map_item_keeps_primary_action_and_path_secondaries() {
        let file = map_item(item(
            ItemKind::File,
            ItemAction::OpenPath {
                path: "/tmp/notes.txt".to_string(),
            },
            vec![
                NamedAction {
                    id: "reveal".to_string(),
                    label: "Reveal in Finder".to_string(),
                    shortcut_hint: "Cmd+R".to_string(),
                    icon_key: Some("finder".to_string()),
                    action: ItemAction::RevealInFinder {
                        path: "/tmp/notes.txt".to_string(),
                    },
                },
                NamedAction {
                    id: "copy-path".to_string(),
                    label: "Copy Path".to_string(),
                    shortcut_hint: "Cmd+Shift+C".to_string(),
                    icon_key: Some("copy".to_string()),
                    action: ItemAction::CopyPath {
                        path: "/tmp/notes.txt".to_string(),
                    },
                },
            ],
            Some("/tmp/notes.txt"),
        ));
        assert_eq!(file.kind, "file");
        assert_eq!(file.primary_action, "open_path");
        assert!(file.can_reveal);
        assert!(file.can_copy_path);
        assert_eq!(file.secondary_actions.len(), 2);
        assert_eq!(
            file.secondary_actions[0].tooltip,
            "Reveal in Finder · ⌥1 · Cmd+R"
        );
        assert_eq!(file.secondary_actions[1].id, "copy-path");
        assert_eq!(
            file.secondary_actions[1].tooltip,
            "Copy Path · ⌥2 · Cmd+Shift+C"
        );
        assert!(file.secondary_actions[1].icon_path.is_empty());
        assert!(file.control_kind.is_empty());

        let calc = map_item(item(
            ItemKind::Calculator,
            ItemAction::CopyText {
                text: "4".to_string(),
            },
            Vec::new(),
            None,
        ));
        assert_eq!(calc.primary_action, "copy_text");
        assert!(!calc.can_reveal);
        assert!(!calc.can_copy_path);

        let trigger = map_item(item(
            ItemKind::Plugin,
            ItemAction::CompleteQuery {
                query: "gh ".to_string(),
            },
            Vec::new(),
            None,
        ));
        assert_eq!(trigger.primary_action, "complete_query");
    }

    #[test]
    fn browser_history_keyword_uses_the_history_pill() {
        let badge = TriggerBadge {
            kind: spark_core::TriggerKind::Plugin,
            keyword: "bh".to_string(),
            label: "Browser History".to_string(),
            icon_key: "globe".to_string(),
            accent_hex: "#64D2FF".to_string(),
            placeholder: "Search browser history".to_string(),
        };
        assert_eq!(resolve_ui_trigger_kind(&badge), "history");
    }

    #[test]
    fn case_color_and_grep_keywords_use_their_own_pills() {
        for (keyword, kind) in [
            ("case", "case"),
            ("color", "color"),
            ("rg", "rg"),
            ("RG", "rg"),
        ] {
            let badge = TriggerBadge {
                kind: spark_core::TriggerKind::Plugin,
                keyword: keyword.to_string(),
                label: keyword.to_string(),
                icon_key: "plugin".to_string(),
                accent_hex: "#000000".to_string(),
                placeholder: String::new(),
            };
            assert_eq!(resolve_ui_trigger_kind(&badge), kind);
        }
    }

    fn assert_same_dir(actual: &Path, expected: &Path) {
        let actual = std::fs::canonicalize(actual).unwrap_or_else(|_| actual.to_path_buf());
        let expected = std::fs::canonicalize(expected).unwrap_or_else(|_| expected.to_path_buf());
        assert_eq!(actual, expected);
    }

    #[test]
    fn resolved_grep_directory_follows_real_browse_targets() {
        let root = std::env::temp_dir().join(format!(
            "spark-grep-resolve-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("clock")
                .as_nanos()
        ));
        std::fs::create_dir_all(root.join("nested")).unwrap();
        let note = root.join("nested").join("note.txt");
        std::fs::write(&note, b"hi").unwrap();

        let nested = resolved_grep_directory(&directory_browse_query(&root.join("nested")))
            .expect("directory browse");
        assert_same_dir(&nested, &root.join("nested"));

        let file = resolved_grep_directory(&note.to_string_lossy()).expect("file parent");
        assert_same_dir(&file, &root.join("nested"));
        assert!(resolved_grep_directory("rg notes").is_none());
        assert!(resolved_grep_directory("notes").is_none());
        assert!(resolved_grep_directory("/this/spark/grep/root/does/not/exist/").is_none());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn browsing_a_directory_updates_live_grep_root() {
        let _guard = launcher_test_guard();
        let runtime = install();
        let root = std::env::temp_dir().join(format!(
            "spark-grep-pin-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("clock")
                .as_nanos()
        ));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("marker.txt"), b"spark-marker").unwrap();
        let snapshot = runtime
            .tokio
            .block_on(search_async(directory_browse_query(&root)));
        assert!(!snapshot.stale);
        assert_same_dir(&runtime.hub.grep_root(), &root);
        let pinned = runtime.hub.grep_root();

        let notes = runtime.tokio.block_on(search_async("notes".to_string()));
        assert!(!notes.stale);
        assert_eq!(runtime.hub.grep_root(), pinned);

        let grep = runtime
            .tokio
            .block_on(search_async("rg spark-marker".to_string()));
        assert!(!grep.stale);
        assert_eq!(runtime.hub.grep_root(), pinned);
        let (dir, files) = runtime.hub.active_context_for_test();
        let dir = dir.expect("browse directory");
        assert_same_dir(&dir, &root);
        assert!(files.is_empty(), "a directory browse clears the selection");

        let marker = root.join("marker.txt");
        let selected = runtime
            .tokio
            .block_on(search_async(marker.to_string_lossy().into_owned()));
        assert!(!selected.stale);
        let (dir, files) = runtime.hub.active_context_for_test();
        let dir = dir.expect("file parent");
        assert_same_dir(&dir, &root);
        assert_eq!(files, vec![marker]);
        let _ = std::fs::remove_dir_all(&root);
    }

    fn app_ref(pid: i32, bundle: Option<&str>, name: Option<&str>) -> FrontmostAppRef {
        FrontmostAppRef {
            pid: Some(pid),
            bundle_id: bundle.map(str::to_owned),
            name: name.map(str::to_owned),
        }
    }

    #[test]
    fn context_provider_summon_plan_covers_finder_terminals_and_editors() {
        let finder = app_ref(11, Some("com.apple.finder"), Some("Finder"));
        let ghostty = app_ref(12, Some("com.mitchellh.ghostty"), Some("Ghostty"));
        let terminal = app_ref(13, Some("com.apple.Terminal"), None);
        let vscode = app_ref(14, Some("com.microsoft.VSCode"), Some("Code"));
        let cursor = app_ref(15, None, Some("Cursor"));
        let zed = app_ref(16, Some("dev.zed.Zed"), Some("Zed"));
        let safari = app_ref(17, Some("com.apple.Safari"), Some("Safari"));
        let registry = ContextProviderRegistry::with_defaults();
        assert_eq!(registry.matching_provider_id(&finder), Some("finder"));
        assert_eq!(registry.matching_provider_id(&ghostty), Some("terminal"));
        assert_eq!(registry.matching_provider_id(&vscode), Some("editor"));
        for app in [&finder, &ghostty, &terminal, &vscode, &cursor, &zed] {
            assert_eq!(plan_plain_summon(app, true), PlainSummonPlan::ActiveContext);
            assert_eq!(plan_plain_summon(app, false), PlainSummonPlan::Empty);
        }
        assert_eq!(plan_plain_summon(&safari, true), PlainSummonPlan::Context);
        assert_eq!(plan_plain_summon(&safari, false), PlainSummonPlan::Context);
        assert!(spark_plugins_builtin::is_supported_browser(
            safari.bundle_id.as_deref(),
            safari.name.as_deref(),
        ));
        assert!(!spark_plugins_builtin::is_supported_browser(
            finder.bundle_id.as_deref(),
            finder.name.as_deref(),
        ));
        assert!(
            browser_summon_target(Some(&crate::window_focus::FrontmostApp {
                pid: 17,
                bundle_id: safari.bundle_id.clone(),
                name: safari.name.clone(),
            }))
            .is_some()
        );
        assert!(
            browser_summon_target(Some(&crate::window_focus::FrontmostApp {
                pid: 11,
                bundle_id: finder.bundle_id.clone(),
                name: finder.name.clone(),
            }))
            .is_none()
        );

        let spark_pid = std::process::id() as i32;
        let spark = crate::window_focus::FrontmostApp {
            pid: spark_pid,
            bundle_id: Some("dev.draki.spark".to_string()),
            name: Some("Spark".to_string()),
        };
        assert!(crate::window_focus::external_frontmost(Some(spark), spark_pid).is_none());
        let ignored = frontmost_app_ref(None);
        assert!(ignored.pid.is_none());
    }

    #[test]
    fn multi_select_context_pins_the_primary_file_and_keeps_every_path() {
        let ctx = ActiveContext {
            provider_id: "finder".to_string(),
            source_app: "Finder".to_string(),
            source_bundle_id: "com.apple.finder".to_string(),
            source_pid: Some(4),
            active_dir: Some(PathBuf::from("/Users/me/Docs")),
            selected_files: vec![
                PathBuf::from("/Users/me/Docs/a.txt"),
                PathBuf::from("/Users/me/Docs/b.txt"),
            ],
        };
        let navigation = active_context_navigation(&ctx);
        assert_eq!(navigation.directory, Some(PathBuf::from("/Users/me/Docs")));
        assert_eq!(navigation.selected_files.len(), 2);
        assert_eq!(
            navigation.select_path.as_deref(),
            Some("/Users/me/Docs/a.txt")
        );
        assert_eq!(navigation.query, "/Users/me/Docs/");

        let terminal = ActiveContext {
            provider_id: "terminal".to_string(),
            source_app: "Ghostty".to_string(),
            source_bundle_id: "com.mitchellh.ghostty".to_string(),
            source_pid: Some(8),
            active_dir: Some(PathBuf::from("/Users/me/proj")),
            selected_files: Vec::new(),
        };
        let navigation = active_context_navigation(&terminal);
        assert_eq!(navigation.query, "/Users/me/proj/");
        assert!(navigation.select_path.is_none());
        assert!(navigation.selected_files.is_empty());
    }

    #[test]
    fn directory_browse_query_keeps_a_trailing_slash() {
        assert_eq!(directory_browse_query(Path::new("/")), "/");
        assert_eq!(directory_browse_query(Path::new("/tmp/docs")), "/tmp/docs/");
        let home = dirs::home_dir().expect("home");
        assert_eq!(directory_browse_query(&home), "~/");
        let nested = home.join("Documents");
        let query = directory_browse_query(&nested);
        assert!(query.starts_with("~/"));
        assert!(query.ends_with('/'));
    }

    #[test]
    fn explicit_trigger_overrides_a_queued_finder_probe() {
        let _guard = launcher_test_guard();
        let runtime = install();
        let (tx, rx) = tokio::sync::oneshot::channel();
        let handle = runtime.tokio.spawn(async move {
            let _ = rx.await;
            Some(ActiveContext {
                provider_id: "finder".to_string(),
                source_app: "Finder".to_string(),
                source_bundle_id: "com.apple.finder".to_string(),
                source_pid: Some(1),
                active_dir: Some(PathBuf::from("/tmp")),
                selected_files: vec![PathBuf::from("/tmp/notes.txt")],
            })
        });
        replace_pending(&runtime, PendingSummon::ActiveContext(handle));
        summon_with_trigger("cb ");
        let snapshot = runtime.tokio.block_on(async {
            tokio::time::timeout(Duration::from_secs(8), take_pending_summon_async())
                .await
                .expect("explicit trigger must not wait on context probe")
        });
        assert!(!snapshot.stale);
        assert_eq!(snapshot.query, "cb ");
        assert!(snapshot.select_path.is_none());
        let _ = tx.send(());
    }

    #[test]
    fn disabled_files_summon_falls_back_to_the_empty_state() {
        let _guard = launcher_test_guard();
        let runtime = install();
        queue_plain_summon(
            &runtime,
            &app_ref(21, Some("com.apple.finder"), Some("Finder")),
            false,
        );
        let snapshot = runtime.tokio.block_on(take_pending_summon_async());
        assert!(!snapshot.stale);
        assert!(
            snapshot.query.is_empty(),
            "files off must not browse Finder"
        );
        assert!(snapshot.select_path.is_none());
        assert_ne!(snapshot.trigger_kind, "files");

        queue_plain_summon(
            &runtime,
            &app_ref(22, Some("com.microsoft.VSCode"), Some("Code")),
            false,
        );
        let editor = runtime.tokio.block_on(take_pending_summon_async());
        assert!(!editor.stale);
        assert!(
            editor.query.is_empty(),
            "files off must not browse an editor"
        );
        assert!(editor.select_path.is_none());
    }

    #[test]
    fn typing_during_the_probe_keeps_the_typed_query() {
        let _guard = launcher_test_guard();
        let runtime = install();
        let (tx, rx) = tokio::sync::oneshot::channel();
        let handle = runtime
            .tokio
            .spawn(async move { rx.await.unwrap_or_default() });
        replace_pending(&runtime, PendingSummon::Context(handle));
        let summon = take_pending_summon_async();
        let typed = search_async("notes".to_string());
        let _ = tx.send(SummonContext::default());
        let (summon, typed) = runtime
            .tokio
            .block_on(async { tokio::join!(summon, typed) });
        assert!(
            summon.stale,
            "a probe that loses the race must not paint over typing"
        );
        assert!(!typed.stale);
        assert_eq!(typed.query, "notes");
    }

    #[test]
    fn finder_directory_browse_pins_the_selected_file() {
        let _guard = launcher_test_guard();
        let runtime = install();
        let was_files = runtime.engine.is_core_plugin_enabled("files");
        runtime.engine.set_core_plugin_enabled("files", true);
        let root = std::env::temp_dir().join(format!(
            "spark-finder-browse-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("clock")
                .as_nanos()
        ));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::create_dir(root.join("zeta")).unwrap();
        let env = root.join(".env");
        std::fs::write(&env, b"secret").unwrap();
        std::fs::write(root.join(".other"), b"no").unwrap();
        for index in 0..20 {
            std::fs::write(root.join(format!("file-{index:02}.txt")), b"x").unwrap();
        }
        let directory = root.clone();
        let primary = env.clone();
        let extra = root.join("zeta");
        let handle = runtime.tokio.spawn(async move {
            Some(ActiveContext {
                provider_id: "finder".to_string(),
                source_app: "Finder".to_string(),
                source_bundle_id: "com.apple.finder".to_string(),
                source_pid: Some(9),
                active_dir: Some(directory),
                selected_files: vec![primary, extra],
            })
        });
        replace_pending(&runtime, PendingSummon::ActiveContext(handle));
        let snapshot = runtime.tokio.block_on(take_pending_summon_async());
        assert_same_dir(&runtime.hub.grep_root(), &root);
        let (dir, files) = runtime.hub.active_context_for_test();
        let dir = dir.expect("summon directory");
        assert_same_dir(&dir, &root);
        assert_eq!(files.len(), 2);
        assert!(spark_core::files::equivalent_paths(
            files[0].to_str().unwrap(),
            env.to_str().unwrap()
        ));
        runtime.engine.set_core_plugin_enabled("files", was_files);
        let _ = std::fs::remove_dir_all(&root);
        assert!(!snapshot.stale);
        assert!(snapshot.query.ends_with('/'));
        assert_eq!(snapshot.trigger_kind, "files");
        assert!(snapshot.items.iter().any(|item| item.title == ".env"));
        assert!(snapshot.items.iter().all(|item| item.title != ".other"));
        let select_path = snapshot.select_path.expect("selected file");
        assert!(spark_core::files::equivalent_paths(
            &select_path,
            env.to_str().unwrap()
        ));
    }

    #[test]
    fn pasteboard_change_count_gates_image_reads() {
        assert!(!pasteboard_image_changed(Some(3), Some(3)));
        assert!(pasteboard_image_changed(Some(3), Some(4)));
        assert!(pasteboard_image_changed(None, Some(1)));
        assert!(!pasteboard_image_changed(Some(1), None));
        assert!(pasteboard_change_count().is_none() || cfg!(target_os = "macos"));
        assert!(clipboard_image_due(Some(3), Some(4), Duration::ZERO));
        assert!(!clipboard_image_due(
            Some(3),
            Some(3),
            Duration::from_secs(3)
        ));
        assert!(!clipboard_image_due(Some(1), None, Duration::from_secs(3)));
        if cfg!(target_os = "macos") {
            assert!(!clipboard_image_due(None, None, CLIPBOARD_IMAGE_FALLBACK));
        } else {
            assert!(!clipboard_image_due(
                None,
                None,
                CLIPBOARD_IMAGE_FALLBACK - Duration::from_millis(1)
            ));
            assert!(clipboard_image_due(None, None, CLIPBOARD_IMAGE_FALLBACK));
        }
    }

    #[test]
    fn new_clipboard_images_keep_path_preview_and_actions() {
        let store = ClipboardStore::open_in_memory().expect("memory clipboard");
        let first =
            record_new_clipboard_image(&store, b"png-one", 12, 8, Some("Notes")).expect("record");
        let (id, path) = first.expect("new image");
        assert!(path.extension().is_some_and(|ext| ext == "png"));
        let duplicate = record_new_clipboard_image(&store, b"png-one", 12, 8, Some("Notes"))
            .expect("duplicate");
        assert!(duplicate.is_none());
        let blocked =
            record_new_clipboard_image(&store, b"png-secret", 4, 4, Some("1Password")).expect("pm");
        assert!(blocked.is_none());

        let image = store
            .search("", 10)
            .expect("search")
            .into_iter()
            .find(|item| item.id == format!("clipboard:{id}"))
            .expect("image row");
        assert_eq!(image.icon_key, "clipboard");
        assert_eq!(image.path.as_deref(), Some(path.to_str().unwrap()));
        let mapped = map_item(image);
        assert_eq!(mapped.icon_key, "clipboard");
        assert_eq!(mapped.path, path.to_string_lossy());
        assert!(mapped.preview_text.contains('×'));
        assert_eq!(mapped.primary_action, "open_path");
        assert!(mapped.can_reveal);

        store.update_ocr_text(id, "Hello Spark").expect("ocr");
        let image = store
            .search("Hello", 10)
            .expect("ocr search")
            .into_iter()
            .next()
            .expect("ocr row");
        let mapped = map_item(image);
        assert!(mapped.preview_text.contains("Hello Spark"));
        assert_eq!(mapped.primary_action, "paste_text");
        assert!(mapped.can_reveal);
        assert_eq!(mapped.icon_key, "clipboard");
    }

    #[test]
    fn file_buffer_search_toggle_and_batch_execution() {
        let _guard = launcher_test_guard();
        let runtime = install();
        lock_mutex(&runtime.file_buffer).clear();

        let empty = runtime.tokio.block_on(search_async("buf".to_string()));
        assert!(!empty.stale);
        assert_eq!(empty.trigger_kind, "buffer");
        assert_eq!(empty.trigger_label, "Buffer");
        assert_eq!(empty.buffer_count, 0);
        assert!(
            empty
                .items
                .iter()
                .any(|item| item.id == "file-buffer:empty")
        );

        let spaced = runtime.tokio.block_on(search_async("buf ".to_string()));
        assert_eq!(spaced.trigger_keyword, "buf");
        assert!(
            spaced
                .items
                .iter()
                .any(|item| item.id == "file-buffer:empty")
        );

        let root = std::env::temp_dir().join(format!(
            "spark-buffer-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("clock")
                .as_nanos()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let notes = root.join("notes.txt");
        let other = root.join("other.txt");
        std::fs::write(&notes, b"hello").unwrap();
        std::fs::write(&other, b"x").unwrap();

        let (toast, count) = toggle_buffered_path(notes.to_str().unwrap());
        assert_eq!(toast, "Added to buffer (1 files)");
        assert_eq!(count, 1);
        let (toast, count) = toggle_buffered_path(other.to_str().unwrap());
        assert_eq!(toast, "Added to buffer (2 files)");
        assert_eq!(count, 2);
        let (toast, count) = toggle_buffered_path(notes.to_str().unwrap());
        assert_eq!(toast, "Removed from buffer (1 files)");
        assert_eq!(count, 1);
        toggle_buffered_path(notes.to_str().unwrap());

        let missing = root.join("gone.txt");
        std::fs::write(&missing, b"z").unwrap();
        toggle_buffered_path(missing.to_str().unwrap());
        std::fs::remove_file(&missing).unwrap();

        let listed = runtime
            .tokio
            .block_on(search_async("buf notes".to_string()));
        assert_eq!(listed.buffer_count, 2);
        assert!(listed.items.iter().any(|item| item.title.contains("Copy")));
        assert!(
            listed
                .items
                .iter()
                .all(|item| item.subtitle.contains("notes.txt"))
        );
        assert!(
            listed
                .items
                .iter()
                .all(|item| item.id != "file-buffer:empty")
        );

        let copy = listed
            .items
            .iter()
            .find(|item| item.id == "file-buffer:copy_absolute_paths")
            .expect("copy action");
        let feedback = runtime.tokio.block_on(activate_async(copy.id.clone()));
        assert!(
            feedback.toast.starts_with("Copied"),
            "copy toast was {}",
            feedback.toast
        );

        let cleared =
            dispatch_buffer_action(&runtime.file_buffer, "clear_buffer", "").expect("clear");
        assert!(cleared.should_clear_buffer);
        assert!(cleared.toast.unwrap().contains("Cleared"));
        assert_eq!(lock_mutex(&runtime.file_buffer).len(), 0);
        let after = runtime.tokio.block_on(search_async("BUF ".to_string()));
        assert_eq!(after.trigger_kind, "buffer");
        assert_eq!(after.buffer_count, 0);
        assert!(
            after
                .items
                .iter()
                .any(|item| item.id == "file-buffer:empty")
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn new_trigger_keywords_use_distinct_pills() {
        for (keyword, kind, label) in [
            ("ql", "quicklink", "Quicklink"),
            ("win", "windows", "Windows"),
            ("menu", "menu", "Menu Bar"),
            ("wm", "window", "Window"),
            ("buf", "buffer", "Buffer"),
        ] {
            let badge = TriggerBadge {
                kind: spark_core::TriggerKind::Plugin,
                keyword: keyword.to_string(),
                label: "Plugin Name".to_string(),
                icon_key: "plugin".to_string(),
                accent_hex: "#000000".to_string(),
                placeholder: "placeholder".to_string(),
            };
            assert_eq!(resolve_ui_trigger_kind(&badge), kind);
            let (resolved, resolved_label, resolved_keyword, _) = trigger_fields(Some(badge));
            assert_eq!(resolved, kind);
            assert_eq!(resolved_label, label);
            assert_eq!(resolved_keyword, keyword);
        }
    }

    #[test]
    fn hash_zip_and_top_triggers_use_distinct_pills() {
        for (keyword, kind, label) in [
            ("hash", "hash", "Hash"),
            ("b64", "hash", "Hash"),
            ("zip", "archive", "Archive"),
            ("top", "top", "Processes"),
        ] {
            let badge = TriggerBadge {
                kind: spark_core::TriggerKind::Plugin,
                keyword: keyword.to_string(),
                label: "Plugin Name".to_string(),
                icon_key: "plugin".to_string(),
                accent_hex: "#000000".to_string(),
                placeholder: "placeholder".to_string(),
            };
            let (resolved, resolved_label, resolved_keyword, _) = trigger_fields(Some(badge));
            assert_eq!(resolved, kind);
            assert_eq!(resolved_label, label);
            assert_eq!(resolved_keyword, keyword);
        }
        let (kind, label, keyword, _) = presented_trigger("b64 hello", None);
        assert_eq!(kind, "hash");
        assert_eq!(label, "Hash");
        assert_eq!(keyword, "b64");
        let (kind, label, _, _) = presented_trigger("zip notes", None);
        assert_eq!(kind, "archive");
        assert_eq!(label, "Archive");
        let (kind, label, _, _) = presented_trigger("top cpu", None);
        assert_eq!(kind, "top");
        assert_eq!(label, "Processes");
    }

    #[test]
    fn builtin_provider_triggers_use_distinct_pills() {
        for (keyword, kind, label) in [
            ("port", "port", "Ports"),
            ("tab", "tabs", "Tabs"),
            ("qr", "qr", "QR Code"),
            ("dk", "docker", "Docker"),
            ("k8s", "k8s", "Kubernetes"),
            ("ssh", "ssh", "SSH"),
            ("crate", "crates", "Crates"),
            ("npm", "npm", "npm"),
            ("clip", "clip", "Clipper"),
            ("otp", "otp", "2FA / Secrets"),
            ("jwt", "jwt", "JWT / Cert"),
            ("img", "image", "Image & Scan"),
            ("pdf", "pdf", "PDF"),
            ("ocr", "ocr", "OCR & QR"),
        ] {
            let badge = TriggerBadge {
                kind: spark_core::TriggerKind::Plugin,
                keyword: keyword.to_string(),
                label: "Plugin Name".to_string(),
                icon_key: "plugin".to_string(),
                accent_hex: "#000000".to_string(),
                placeholder: "placeholder".to_string(),
            };
            let (resolved, resolved_label, resolved_keyword, placeholder) =
                trigger_fields(Some(badge));
            assert_eq!(resolved, kind, "{keyword}");
            assert_eq!(resolved_label, label, "{keyword}");
            assert_eq!(resolved_keyword, keyword);
            assert_eq!(placeholder, "placeholder");
            let (bare_kind, bare_label, bare_keyword, bare_placeholder) =
                presented_trigger(&format!("{keyword} sample"), None);
            assert_eq!(bare_kind, kind, "{keyword}");
            assert_eq!(bare_label, label, "{keyword}");
            assert_eq!(bare_keyword, keyword);
            assert!(!bare_placeholder.is_empty(), "{keyword}");
        }
        assert!(presented_trigger("hello", None).0 == "none");
    }

    #[test]
    fn non_browser_summon_clears_stale_browser_context() {
        use spark_core::{AsyncPluginProvider, QueryContext};

        use tokio_util::sync::CancellationToken;

        let _guard = launcher_test_guard();
        let runtime = install();
        let hub = std::sync::Arc::clone(&runtime.hub);
        hub.set_active_browser_context(
            Some("com.apple.Safari".to_string()),
            Some(spark_plugins_builtin::ActiveBrowserTab {
                browser_id: "safari".to_string(),
                browser_name: "Safari".to_string(),
                bundle_id: "com.apple.Safari".to_string(),
                title: "Spark Tab".to_string(),
                url: "https://example.com/spark-tab".to_string(),
            }),
        );
        let finder = crate::window_focus::FrontmostApp {
            pid: 4,
            bundle_id: Some("com.apple.finder".to_string()),
            name: Some("Finder".to_string()),
        };
        queue_browser_context(&runtime, Some(&finder));
        assert!(lock_mutex(&runtime.pending_browser).is_none());
        let items = runtime.tokio.block_on(async move {
            tokio::time::timeout(
                Duration::from_secs(5),
                AsyncPluginProvider::query(
                    hub.as_ref(),
                    QueryContext {
                        generation: 1,
                        raw_query: "clip ".to_string(),
                        trigger: Some("clip".to_string()),
                        terms: String::new(),
                        limit: 8,
                    },
                    CancellationToken::new(),
                ),
            )
            .await
            .expect("clip query")
        });
        assert!(items.iter().any(|item| item.id == "web-clipper:hint"));
        assert!(items.iter().all(|item| item.id != "web-clipper:clean-url"));
        queue_browser_context(&runtime, None);
    }

    #[test]
    fn activating_a_placeholder_snippet_returns_fill_fields() {
        let _guard = launcher_test_guard();
        let runtime = install();
        let name = format!("Fill Probe {}", std::process::id());
        let created = runtime
            .hub
            .upsert_snippet(
                None,
                name.clone(),
                vec!["fillprobe".to_string()],
                "Hello ${1:Name} / ${2:Topic}".to_string(),
            )
            .expect("create snippet");
        let saved = created
            .iter()
            .find(|snippet| snippet.name == name)
            .expect("saved snippet");
        let feedback = runtime.snippet_fill_feedback(&saved.id);
        assert!(feedback.toast.is_empty());
        assert!(!feedback.refresh);
        assert_eq!(feedback.snippet_fill_name, name);
        assert_eq!(feedback.snippet_fill_body, "Hello ${1:Name} / ${2:Topic}");
        assert_eq!(feedback.snippet_fill_fields.len(), 2);
        assert_eq!(feedback.snippet_fill_fields[0].index, 1);
        assert_eq!(feedback.snippet_fill_fields[0].label, "Name");
        assert_eq!(feedback.snippet_fill_fields[0].value, "Name");
        assert_eq!(feedback.snippet_fill_fields[1].label, "Topic");
        assert_eq!(feedback.snippet_fill_fields[1].value, "Topic");
        let missing = runtime.snippet_fill_feedback("missing-snippet");
        assert_eq!(missing.toast, "Snippet was not found");
        assert!(missing.snippet_fill_id.is_empty());
        runtime
            .hub
            .delete_snippet(&saved.id)
            .expect("delete snippet");
    }

    #[test]
    fn vim_mode_preference_defaults_on_and_roundtrips_without_dropping_keys() {
        let _guard = launcher_test_guard();
        let path = spark_config_dir().join("preferences.json");
        let _ = std::fs::remove_file(&path);
        assert!(load_vim_mode());
        std::fs::create_dir_all(spark_config_dir()).unwrap();
        std::fs::write(&path, br#"{"theme":"dark"}"#).unwrap();
        assert!(load_vim_mode());
        save_vim_mode(false).unwrap();
        assert!(!load_vim_mode());
        let saved: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(saved["theme"], "dark");
        assert_eq!(saved["vim_mode"], false);
        save_vim_mode(true).unwrap();
        assert!(load_vim_mode());
    }

    #[test]
    fn yank_selected_value_picks_path_url_result_or_text() {
        let file = yank_selected_value(&YankSource {
            kind: "file",
            title: "notes",
            subtitle: "txt",
            path: "/tmp/notes.txt",
            preview_text: "ignore preview path",
            badge: "",
            icon_key: "file",
        })
        .unwrap();
        assert_eq!(file.text, "/tmp/notes.txt");
        assert_eq!(file.toast, "Copied path");
        let web = yank_selected_value(&YankSource {
            kind: "web",
            title: "Search",
            subtitle: "https://example.com/?q=rust",
            path: "",
            preview_text: "",
            badge: "",
            icon_key: "web",
        })
        .unwrap();
        assert_eq!(web.toast, "Copied URL");
        assert!(web.text.contains("example.com"));
        let calc = yank_selected_value(&YankSource {
            kind: "calc",
            title: "4",
            subtitle: "2+2 = 4",
            path: "",
            preview_text: "",
            badge: "",
            icon_key: "calc",
        })
        .unwrap();
        assert_eq!(calc.text, "4");
        assert_eq!(calc.toast, "Copied result");
        let clip = yank_selected_value(&YankSource {
            kind: "clipboard",
            title: "Hello",
            subtitle: "Clipboard",
            path: "/tmp/should-not-win.png",
            preview_text: "Hello Spark",
            badge: "",
            icon_key: "clipboard",
        })
        .unwrap();
        assert_eq!(clip.text, "Hello Spark");
        assert_eq!(clip.toast, "Copied text");
        let snippet = yank_selected_value(&YankSource {
            kind: "plugin",
            title: "Sig",
            subtitle: "short",
            path: "",
            preview_text: "full snippet body",
            badge: "Snippet",
            icon_key: "snippet",
        })
        .unwrap();
        assert_eq!(snippet.text, "full snippet body");
        assert_eq!(snippet.toast, "Copied text");
    }

    #[test]
    fn preview_snapshot_propagates_rich_file_fields() {
        let preview = spark_core::FilePreview {
            path: "/tmp/clip.png".to_string(),
            name: "clip.png".to_string(),
            kind: "image".to_string(),
            language: String::new(),
            summary: "1920 × 1080".to_string(),
            markdown: String::new(),
            entries: Vec::new(),
            truncated: false,
            image_path: "/tmp/cache/clip.png".to_string(),
            width: 1920,
            height: 1080,
            page: 2,
            page_count: 12,
            duration_ms: 16_000,
        };
        let snapshot = PreviewSnapshot::from_core(preview);
        assert!(!snapshot.stale);
        assert_eq!(snapshot.image_path, "/tmp/cache/clip.png");
        assert_eq!(snapshot.width, 1920);
        assert_eq!(snapshot.height, 1080);
        assert_eq!(snapshot.page, 2);
        assert_eq!(snapshot.page_count, 12);
        assert_eq!(snapshot.duration_ms, 16_000);
        let stale = PreviewSnapshot::stale();
        assert!(stale.stale);
        assert!(stale.image_path.is_empty());
        assert_eq!(stale.width, 0);
        assert_eq!(stale.height, 0);
        assert_eq!(stale.page, 0);
        assert_eq!(stale.page_count, 0);
        assert_eq!(stale.duration_ms, 0);
    }

    #[test]
    fn quick_look_file_ignores_non_files_and_records_real_paths() {
        let _guard = super::launcher_test_guard();
        let _ = super::take_quick_look_log();
        assert!(!super::quick_look_file(""));
        assert!(!super::quick_look_file("   "));
        let missing = std::env::temp_dir().join(format!(
            "spark-missing-ql-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("clock")
                .as_nanos()
        ));
        assert!(!super::quick_look_file(&missing.to_string_lossy()));
        let dir = std::env::temp_dir().join(format!(
            "spark-ql-dir-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("clock")
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        assert!(!super::quick_look_file(&dir.to_string_lossy()));
        assert!(super::take_quick_look_log().is_empty());

        let file = dir.join("notes.txt");
        std::fs::write(&file, b"hi").unwrap();
        assert!(super::quick_look_file(&file.to_string_lossy()));
        let logged = super::take_quick_look_log();
        assert_eq!(logged.len(), 1);
        assert!(logged[0].ends_with("notes.txt"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn secondary_slot_reentry_guard_is_400ms_per_slot() {
        let _guard = launcher_test_guard();
        super::reset_secondary_slot_guard();
        let start = std::time::Instant::now();
        assert!(super::claim_secondary_slot_at(0, start));
        assert!(!super::claim_secondary_slot_at(
            0,
            start + Duration::from_millis(399)
        ));
        assert!(super::claim_secondary_slot_at(
            1,
            start + Duration::from_millis(10)
        ));
        assert!(!super::claim_secondary_slot_at(
            1,
            start + Duration::from_millis(409)
        ));
        assert!(super::claim_secondary_slot_at(
            1,
            start + Duration::from_millis(410)
        ));
        assert!(super::claim_secondary_slot_at(
            0,
            start + Duration::from_millis(410)
        ));
        super::reset_secondary_slot_guard();
    }

    #[test]
    fn open_with_app_argv_uses_open_or_the_binary_and_never_a_shell() {
        let name = super::open_with_app_argv("Terminal", "/tmp/notes.txt");
        let bundle = super::open_with_app_argv(
            "/System/Applications/Utilities/Terminal.app",
            "/tmp/notes.txt",
        );
        let binary = super::open_with_app_argv("/usr/local/bin/code", "/tmp/notes.txt");
        for program in [&name.program, &bundle.program, &binary.program] {
            assert_ne!(program, "sh");
            assert_ne!(program, "/bin/sh");
            assert_ne!(program, "/bin/bash");
            assert_ne!(program, "cmd");
            assert_ne!(program, "powershell");
        }
        if cfg!(target_os = "macos") {
            assert_eq!(name.program, "/usr/bin/open");
            assert_eq!(
                name.args,
                ["/usr/bin/open", "-a", "Terminal", "--", "/tmp/notes.txt"][1..]
                    .iter()
                    .map(|part| (*part).to_string())
                    .collect::<Vec<_>>()
            );
            assert_eq!(
                name.args,
                vec![
                    "-a".to_string(),
                    "Terminal".to_string(),
                    "--".to_string(),
                    "/tmp/notes.txt".to_string()
                ]
            );
            assert_eq!(bundle.program, "/usr/bin/open");
            assert_eq!(
                bundle.args[1],
                "/System/Applications/Utilities/Terminal.app"
            );
            assert_eq!(binary.program, "/usr/local/bin/code");
            assert_eq!(binary.args, vec!["/tmp/notes.txt".to_string()]);
        } else {
            assert_eq!(name.program, "Terminal");
            assert_eq!(name.args, vec!["/tmp/notes.txt".to_string()]);
            assert_eq!(
                bundle.program,
                "/System/Applications/Utilities/Terminal.app"
            );
            assert_eq!(bundle.args, vec!["/tmp/notes.txt".to_string()]);
            assert_eq!(binary.program, "/usr/local/bin/code");
        }
    }

    #[test]
    fn copy_toasts_follow_the_named_secondary_id() {
        assert_eq!(
            super::copy_toast(Some("copy-path"), "~/notes", false),
            "Copied path: ~/notes"
        );
        assert_eq!(
            super::copy_toast(Some("copy-absolute-path"), "/tmp/notes", true),
            "Copied absolute path: /tmp/notes"
        );
        assert_eq!(
            super::copy_toast(Some("copy-name"), "notes.txt", false),
            "Copied filename: notes.txt"
        );
        assert_eq!(super::copy_toast(None, "4", false), "Copied");
        assert_eq!(
            super::copy_toast(None, "/tmp/notes", true),
            "Copied path: /tmp/notes"
        );
    }

    #[test]
    fn secondary_projection_keeps_five_slots_and_flattens_choices() {
        let actions = (0..6)
            .map(|index| NamedAction {
                id: format!("slot-{index}"),
                label: format!("Action {index}"),
                shortcut_hint: String::new(),
                icon_key: None,
                action: ItemAction::CopyText {
                    text: index.to_string(),
                },
            })
            .collect();
        let mut row = item(
            ItemKind::SystemSetting,
            ItemAction::CopyText {
                text: "primary".to_string(),
            },
            actions,
            None,
        );
        row.control = Some(ItemControl::Choices {
            selected: "bottom".to_string(),
            options: vec![ControlChoice {
                value: "bottom".to_string(),
                label: "Bottom".to_string(),
                action: ItemAction::CopyText {
                    text: "bottom".to_string(),
                },
            }],
        });
        let mapped = map_item(row);
        assert_eq!(mapped.secondary_actions.len(), 5);
        assert_eq!(mapped.secondary_actions[0].tooltip, "Action 0 · ⌥1");
        assert_eq!(mapped.secondary_actions[4].tooltip, "Action 4 · ⌥5");
        assert_eq!(mapped.control_kind, "choices");
        assert_eq!(mapped.control_value, "bottom");
        assert_eq!(mapped.control_options[0].label, "Bottom");
        assert!(!mapped.control_checked);
    }

    #[test]
    fn dock_and_finder_actions_are_the_only_focus_guards() {
        assert!(super::restarts_dock_or_finder(
            "os-system",
            "direct:dock-autohide",
            "ignored"
        ));
        assert!(super::restarts_dock_or_finder(
            "os-system",
            "direct:finder-desktop",
            ""
        ));
        assert!(super::restarts_dock_or_finder(
            "os-system",
            "apply",
            "dock position"
        ));
        assert!(super::restarts_dock_or_finder(
            "os-system",
            "apply",
            "finder hidden"
        ));
        assert!(!super::restarts_dock_or_finder(
            "os-system",
            "direct:dark-mode",
            "appearance"
        ));
        assert!(!super::restarts_dock_or_finder(
            "snippets",
            "direct:dock-autohide",
            "dock"
        ));
    }

    fn seed_latest(runtime: &SparkRuntime, query: &str, items: Vec<SearchItem>) {
        let mut latest = lock_mutex(&runtime.latest);
        latest.generation = latest.generation.saturating_add(1);
        latest.query = query.to_string();
        latest.items = items;
    }

    #[test]
    fn activate_secondary_reentry_swallows_the_same_slot() {
        let _guard = launcher_test_guard();
        super::reset_secondary_slot_guard();
        let runtime = install();
        let row = item(
            ItemKind::File,
            ItemAction::OpenPath {
                path: "/tmp/notes.txt".to_string(),
            },
            vec![
                NamedAction {
                    id: "copy-name".to_string(),
                    label: "Copy Name".to_string(),
                    shortcut_hint: String::new(),
                    icon_key: Some("filename".to_string()),
                    action: ItemAction::CopyText {
                        text: "notes.txt".to_string(),
                    },
                },
                NamedAction {
                    id: "copy-path".to_string(),
                    label: "Copy Path".to_string(),
                    shortcut_hint: String::new(),
                    icon_key: Some("copy".to_string()),
                    action: ItemAction::CopyText {
                        text: "~/notes.txt".to_string(),
                    },
                },
            ],
            Some("/tmp/notes.txt"),
        );
        seed_latest(&runtime, "", vec![row]);
        let first = runtime
            .tokio
            .block_on(activate_secondary_async("id".to_string(), 0));
        let repeat = runtime
            .tokio
            .block_on(activate_secondary_async("id".to_string(), 0));
        assert!(
            first.toast.starts_with("Copied filename:") || first.toast.starts_with("Copy failed"),
            "{}",
            first.toast
        );
        assert!(repeat.toast.is_empty(), "{}", repeat.toast);
        super::reset_secondary_slot_guard();
        let other = runtime
            .tokio
            .block_on(activate_secondary_async("id".to_string(), 1));
        assert!(
            other.toast.starts_with("Copied path:") || other.toast.starts_with("Copy failed"),
            "{}",
            other.toast
        );
        super::reset_secondary_slot_guard();
    }

    #[test]
    fn activate_control_reads_latest_and_refresh_results_keeps_the_query() {
        let _guard = launcher_test_guard();
        let runtime = install();
        let mut toggle = item(
            ItemKind::SystemSetting,
            ItemAction::CopyText {
                text: "primary".to_string(),
            },
            Vec::new(),
            None,
        );
        toggle.id = "toggle-row".to_string();
        toggle.control = Some(ItemControl::Toggle {
            checked: true,
            action: ItemAction::CompleteQuery {
                query: "spark-control-toggle".to_string(),
            },
        });
        let mut choices = item(
            ItemKind::SystemSetting,
            ItemAction::CopyText {
                text: "primary".to_string(),
            },
            Vec::new(),
            None,
        );
        choices.id = "choice-row".to_string();
        choices.control = Some(ItemControl::Choices {
            selected: "light".to_string(),
            options: vec![
                ControlChoice {
                    value: "light".to_string(),
                    label: "Light".to_string(),
                    action: ItemAction::CompleteQuery {
                        query: "spark-light".to_string(),
                    },
                },
                ControlChoice {
                    value: "dark".to_string(),
                    label: "Dark".to_string(),
                    action: ItemAction::CompleteQuery {
                        query: "spark-dark".to_string(),
                    },
                },
            ],
        });
        seed_latest(&runtime, "sys", vec![toggle, choices]);
        let missing = runtime.tokio.block_on(activate_control_async(
            "choice-row".to_string(),
            "nope".to_string(),
        ));
        assert!(!missing.refresh);
        assert!(missing.toast.contains("option"), "{}", missing.toast);

        seed_latest(
            &runtime,
            "sys",
            vec![item(
                ItemKind::SystemSetting,
                ItemAction::CopyText {
                    text: "primary".to_string(),
                },
                Vec::new(),
                None,
            )],
        );
        // re-seed the real rows after the missing-option lookup consumed nothing
        let mut toggle = item(
            ItemKind::SystemSetting,
            ItemAction::CopyText {
                text: "primary".to_string(),
            },
            Vec::new(),
            None,
        );
        toggle.id = "toggle-row".to_string();
        toggle.control = Some(ItemControl::Toggle {
            checked: false,
            action: ItemAction::CompleteQuery {
                query: "spark-control-toggle".to_string(),
            },
        });
        seed_latest(&runtime, "sys", vec![toggle]);
        let toggled = runtime.tokio.block_on(activate_control_async(
            "toggle-row".to_string(),
            String::new(),
        ));
        assert!(toggled.refresh, "{}", toggled.toast);
        assert_eq!(toggled.search.query, "spark-control-toggle");

        let refreshed = runtime.tokio.block_on(runtime.finish_plugin_outcome(
            "notes",
            "toggle-row",
            PluginActionOutcome {
                refresh_results: true,
                toast: Some("Dock updated".to_string()),
                ..PluginActionOutcome::default()
            },
        ));
        assert!(refreshed.refresh);
        assert_eq!(refreshed.toast, "Dock updated");
        assert_eq!(refreshed.search.query, "notes");
        assert!(!refreshed.search.stale);

        let replaced = runtime.tokio.block_on(runtime.finish_plugin_outcome(
            "notes",
            "toggle-row",
            PluginActionOutcome {
                refresh_results: true,
                replace_query: Some("cb ".to_string()),
                toast: Some("moved".to_string()),
                ..PluginActionOutcome::default()
            },
        ));
        assert_eq!(replaced.toast, "moved");
        assert_eq!(replaced.search.query, "cb ");
        assert!(replaced.refresh);
    }
}
