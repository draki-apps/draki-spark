//! Async launcher engine: trigger routing, cancellation, and provider fan-out.

mod discovery;
mod providers;
mod route;
mod search;
mod tiers;

#[cfg(test)]
mod test_support;
#[cfg(test)]
mod tests_lifecycle;
#[cfg(test)]
mod tests_permissions;
#[cfg(test)]
mod tests_query;

use std::collections::HashMap;
use std::future::Future;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};

use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;

use crate::apps::AppIndex;
use crate::calculator::CalculatorEngine;
use crate::clipboard::ClipboardStore;
use crate::context_rank::SummonContext;
use crate::files::is_path_browse_query;
use crate::model::{
    AsyncClose, AsyncPluginProvider, PluginActionOutcome, PluginTriggerMeta, QueryContext,
    QueryResponse, SearchItem, TaskScope, TriggerBadge,
};
#[cfg(test)]
use crate::permissions::OsPermissionStatus;
use crate::web_search::WebSearchRegistry;

use providers::write_apps;
use route::{
    browse_keyword, clipboard_badge, files_badge, plugin_badge, split_first_token,
    terms_after_keyword,
};
pub struct SparkEngine {
    scope: TaskScope,
    web_search: WebSearchRegistry,
    calculator: CalculatorEngine,
    apps: Arc<RwLock<AppIndex>>,
    clipboard: Arc<ClipboardStore>,
    plugins: Arc<dyn AsyncPluginProvider>,
    web_search_enabled: AtomicBool,
    calculator_enabled: AtomicBool,
    clipboard_enabled: AtomicBool,
    files_enabled: AtomicBool,
    #[cfg(test)]
    file_search_fanouts: AtomicU64,
    usage_counts: Mutex<HashMap<String, u32>>,
    latches: Mutex<HashMap<String, String>>,
    generation: AtomicU64,
    active_cancel: Mutex<Option<CancellationToken>>,
    /// Injected permission cards for deterministic pre-flight tests. `None` uses the live probe.
    #[cfg(test)]
    test_os_statuses: Mutex<Option<Vec<OsPermissionStatus>>>,
}

impl SparkEngine {
    /// Builds an engine that scans the local application index.
    pub fn new(clipboard: Arc<ClipboardStore>, plugins: Arc<dyn AsyncPluginProvider>) -> Self {
        Self::with_apps(AppIndex::scan_system(), clipboard, plugins)
    }

    /// Builds an engine around a prepared application index.
    pub fn with_apps(
        apps: AppIndex,
        clipboard: Arc<ClipboardStore>,
        plugins: Arc<dyn AsyncPluginProvider>,
    ) -> Self {
        Self {
            scope: TaskScope::new(),
            web_search: WebSearchRegistry::with_defaults(),
            calculator: CalculatorEngine::new(),
            apps: Arc::new(RwLock::new(apps)),
            clipboard,
            plugins,
            web_search_enabled: AtomicBool::new(true),
            calculator_enabled: AtomicBool::new(true),
            clipboard_enabled: AtomicBool::new(true),
            files_enabled: AtomicBool::new(true),
            #[cfg(test)]
            file_search_fanouts: AtomicU64::new(0),
            usage_counts: Mutex::new(HashMap::new()),
            latches: Mutex::new(HashMap::new()),
            generation: AtomicU64::new(0),
            active_cancel: Mutex::new(None),
            #[cfg(test)]
            test_os_statuses: Mutex::new(None),
        }
    }

    /// Enables or disables a core toggleable capability (`web-search`, `calculator`, `clipboard`, `files`).
    pub fn set_core_plugin_enabled(&self, id: &str, enabled: bool) -> bool {
        match id {
            "web-search" => {
                self.web_search_enabled.store(enabled, Ordering::Release);
                true
            }
            "calculator" => {
                self.calculator_enabled.store(enabled, Ordering::Release);
                true
            }
            "clipboard" => {
                self.clipboard_enabled.store(enabled, Ordering::Release);
                true
            }
            "files" => {
                self.files_enabled.store(enabled, Ordering::Release);
                true
            }
            _ => false,
        }
    }

    /// Reports whether a core toggleable capability is currently enabled.
    pub fn is_core_plugin_enabled(&self, id: &str) -> bool {
        match id {
            "web-search" => self.web_search_enabled.load(Ordering::Acquire),
            "calculator" => self.calculator_enabled.load(Ordering::Acquire),
            "clipboard" => self.clipboard_enabled.load(Ordering::Acquire),
            "files" => self.files_enabled.load(Ordering::Acquire),
            _ => false,
        }
    }

    /// Classifies `raw` into a trigger badge and the provider query context.
    pub fn parse_query(
        &self,
        raw: &str,
        generation: u64,
        limit: usize,
    ) -> (QueryContext, Option<TriggerBadge>) {
        let (trigger, terms, badge) = self.classify(raw.trim());
        let context = QueryContext {
            generation,
            raw_query: raw.to_string(),
            trigger,
            terms,
            limit,
        };
        (context, badge)
    }

    /// Runs one search generation with a default summon context.
    pub async fn search(&self, raw_query: &str, limit: usize) -> QueryResponse {
        self.search_with_context(raw_query, limit, &SummonContext::default())
            .await
    }

    /// Runs one search generation, cancelling the previous generation immediately.
    ///
    /// Empty queries never wake SQLite, WASM plugins, or filesystem providers: they return
    /// zero-I/O lazy drill-down rows ranked using `summon_ctx` (promoting Clipboard History
    /// and Snippets when summoned inside a text input).
    pub async fn search_with_context(
        &self,
        raw_query: &str,
        limit: usize,
        summon_ctx: &SummonContext,
    ) -> QueryResponse {
        search::search_with_context(self, raw_query, limit, summon_ctx).await
    }

    /// Records that `item_id` was activated for `raw_query`.
    pub fn record_activation(&self, raw_query: &str, item_id: &str) {
        {
            let mut apps = write_apps(&self.apps);
            apps.record_launch(item_id, raw_query);
        }
        {
            let mut usage = self
                .usage_counts
                .lock()
                .expect("spark-engine usage_counts mutex poisoned");
            let entry = usage.entry(item_id.to_string()).or_insert(0);
            *entry = entry.saturating_add(1);
        }
        let (parsed, _) = self.parse_query(raw_query, 0, 1);
        let normalized = parsed.terms.trim().to_ascii_lowercase();
        if !normalized.is_empty() {
            let mut latches = self
                .latches
                .lock()
                .expect("spark-engine latches mutex poisoned");
            latches.insert(normalized, item_id.to_string());
        }
    }

    /// Runs a plugin-owned action with a cancellation token tied to this engine.
    pub async fn execute_plugin_action(
        &self,
        plugin_id: &str,
        action_id: &str,
        payload: &str,
    ) -> anyhow::Result<PluginActionOutcome> {
        let cancel = self.scope.token().child_token();
        let execute = self
            .plugins
            .execute(plugin_id, action_id, payload, cancel.clone());
        tokio::select! {
            biased;
            _ = cancel.cancelled() => Err(anyhow::anyhow!("plugin action cancelled")),
            result = execute => result,
        }
    }

    /// Replaces the application index with a fresh system scan.
    pub fn reload_apps(&self) {
        let mut apps = write_apps(&self.apps);
        *apps = AppIndex::scan_system();
    }

    /// Cancels the in-flight [`Self::search`] or [`Self::search_with_context`], if any.
    ///
    /// The host calls this as soon as a newer keystroke enters its debounce window, so a slow
    /// `mdfind` or plugin query stops before that window elapses. This does not start a new
    /// engine generation; the cancelled call returns with its existing generation.
    pub fn cancel_active_search(&self) {
        let mut active = self
            .active_cancel
            .lock()
            .expect("spark-engine active_cancel mutex poisoned");
        if let Some(previous) = active.take() {
            previous.cancel();
        }
    }

    /// Static plugin triggers, without waking plugin instances.
    pub fn plugin_triggers(&self) -> Vec<PluginTriggerMeta> {
        self.plugins.static_triggers()
    }

    /// Shared cached static plugin triggers, avoiding per-keystroke vector clones.
    pub fn cached_plugin_triggers(&self) -> Arc<Vec<PluginTriggerMeta>> {
        self.plugins.cached_static_triggers()
    }

    /// Shared clipboard history owned by the engine.
    pub fn clipboard(&self) -> &Arc<ClipboardStore> {
        &self.clipboard
    }

    fn classify(&self, trimmed: &str) -> (Option<String>, String, Option<TriggerBadge>) {
        if trimmed.is_empty() {
            return (None, String::new(), None);
        }
        if is_path_browse_query(trimmed) {
            if !self.is_core_plugin_enabled("files") {
                return (None, trimmed.to_string(), None);
            }
            let keyword = browse_keyword(trimmed);
            return (
                Some(keyword.to_string()),
                trimmed.to_string(),
                Some(files_badge(keyword)),
            );
        }
        let (keyword, rest) = split_first_token(trimmed);
        if self.is_core_plugin_enabled("clipboard") && keyword.eq_ignore_ascii_case("cb") {
            return (
                Some("cb".to_string()),
                rest.to_string(),
                Some(clipboard_badge()),
            );
        }
        if self.is_core_plugin_enabled("files")
            && keyword.eq_ignore_ascii_case("f")
            && !rest.is_empty()
        {
            return (
                Some("f".to_string()),
                rest.to_string(),
                Some(files_badge("f")),
            );
        }
        if let Some(meta) = self.plugin_for(keyword) {
            return (
                Some(meta.trigger.clone()),
                rest.to_string(),
                Some(plugin_badge(&meta)),
            );
        }
        if self.is_core_plugin_enabled("web-search")
            && let Some((badge, _)) = self.web_search.match_trigger(trimmed)
        {
            let terms = terms_after_keyword(trimmed, &badge.keyword);
            let trigger = Some(badge.keyword.clone());
            return (trigger, terms, Some(badge));
        }
        if self.is_core_plugin_enabled("files") && is_path_browse_query(trimmed) {
            let keyword = browse_keyword(trimmed);
            return (
                Some(keyword.to_string()),
                trimmed.to_string(),
                Some(files_badge(keyword)),
            );
        }
        (None, trimmed.to_string(), None)
    }

    fn plugin_for(&self, keyword: &str) -> Option<PluginTriggerMeta> {
        self.plugins
            .cached_static_triggers()
            .iter()
            .find(|meta| meta.trigger.eq_ignore_ascii_case(keyword))
            .cloned()
    }

    fn supersede(&self, cancel: CancellationToken) {
        let mut active = self
            .active_cancel
            .lock()
            .expect("spark-engine active_cancel mutex poisoned");
        if let Some(previous) = active.replace(cancel) {
            previous.cancel();
        }
    }

    fn fanout<F>(&self, tasks: &mut JoinSet<Vec<SearchItem>>, cancel: CancellationToken, work: F)
    where
        F: Future<Output = Vec<SearchItem>> + Send + 'static,
    {
        let (sender, receiver) = tokio::sync::oneshot::channel();
        drop(self.scope.spawn(async move {
            tokio::select! {
                biased;
                _ = cancel.cancelled() => {}
                items = work => {
                    let _ = sender.send(items);
                }
            }
        }));
        tasks.spawn(async move { receiver.await.unwrap_or_default() });
    }

    fn record_file_search(&self) {
        #[cfg(test)]
        {
            self.file_search_fanouts.fetch_add(1, Ordering::Relaxed);
        }
    }
}

impl Drop for SparkEngine {
    fn drop(&mut self) {
        self.scope.cancel();
    }
}

impl AsyncClose for SparkEngine {
    fn close(&self) -> impl Future<Output = ()> + Send {
        self.scope.close()
    }
}
