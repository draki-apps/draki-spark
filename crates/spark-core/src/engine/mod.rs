//! Async launcher engine: trigger routing, cancellation, frecency persistence, and provider fan-out.

mod discovery;
pub mod frecency;
mod instant;
mod providers;
mod route;
mod search;
mod tiers;

#[cfg(test)]
mod test_support;
#[cfg(test)]
mod tests_frecency;
#[cfg(test)]
mod tests_instant;
#[cfg(test)]
mod tests_lifecycle;
#[cfg(test)]
mod tests_permissions;
#[cfg(test)]
mod tests_query;

use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};

use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;

pub use frecency::{FrecencyEntry, FrecencyStore, HALF_LIFE_DAYS, LATCH_MIN_CONSECUTIVE};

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

const WEB_SEARCH_CONFIG_FILE: &str = "web_search.json";

pub struct SparkEngine {
    scope: TaskScope,
    config_dir: PathBuf,
    web_search: WebSearchRegistry,
    calculator: CalculatorEngine,
    apps: Arc<RwLock<AppIndex>>,
    clipboard: Arc<ClipboardStore>,
    plugins: Arc<dyn AsyncPluginProvider>,
    frecency: FrecencyStore,
    warm_files: Arc<Mutex<instant::WarmFileCache>>,
    web_search_enabled: AtomicBool,
    calculator_enabled: AtomicBool,
    clipboard_enabled: AtomicBool,
    files_enabled: AtomicBool,
    #[cfg(test)]
    file_search_fanouts: AtomicU64,
    generation: AtomicU64,
    active_cancel: Mutex<Option<CancellationToken>>,
    #[cfg(test)]
    test_os_statuses: Mutex<Option<Vec<OsPermissionStatus>>>,
}

impl SparkEngine {
    pub fn new(clipboard: Arc<ClipboardStore>, plugins: Arc<dyn AsyncPluginProvider>) -> Self {
        Self::with_apps(AppIndex::scan_system(), clipboard, plugins)
    }

    pub fn with_apps(
        apps: AppIndex,
        clipboard: Arc<ClipboardStore>,
        plugins: Arc<dyn AsyncPluginProvider>,
    ) -> Self {
        let config_dir = default_engine_config_dir();
        let frecency = FrecencyStore::open_default();
        Self::with_storage(apps, clipboard, plugins, &config_dir, frecency)
    }

    pub fn with_storage(
        apps: AppIndex,
        clipboard: Arc<ClipboardStore>,
        plugins: Arc<dyn AsyncPluginProvider>,
        config_dir: &Path,
        frecency: FrecencyStore,
    ) -> Self {
        let web_search =
            WebSearchRegistry::load_or_default(&config_dir.join(WEB_SEARCH_CONFIG_FILE));
        Self {
            scope: TaskScope::new(),
            config_dir: config_dir.to_path_buf(),
            web_search,
            calculator: CalculatorEngine::new(),
            apps: Arc::new(RwLock::new(apps)),
            clipboard,
            plugins,
            frecency,
            warm_files: Arc::new(Mutex::new(instant::WarmFileCache::default())),
            web_search_enabled: AtomicBool::new(true),
            calculator_enabled: AtomicBool::new(true),
            clipboard_enabled: AtomicBool::new(true),
            files_enabled: AtomicBool::new(true),
            #[cfg(test)]
            file_search_fanouts: AtomicU64::new(0),
            generation: AtomicU64::new(0),
            active_cancel: Mutex::new(None),
            #[cfg(test)]
            test_os_statuses: Mutex::new(None),
        }
    }

    pub fn frecency(&self) -> &FrecencyStore {
        &self.frecency
    }

    pub fn set_core_plugin_enabled(&self, id: &str, enabled: bool) -> bool {
        let target = match id {
            "web-search" => &self.web_search_enabled,
            "calculator" => &self.calculator_enabled,
            "clipboard" => &self.clipboard_enabled,
            "files" => &self.files_enabled,
            _ => return false,
        };
        target.store(enabled, Ordering::Release);
        true
    }

    pub fn is_core_plugin_enabled(&self, id: &str) -> bool {
        match id {
            "web-search" => self.web_search_enabled.load(Ordering::Acquire),
            "calculator" => self.calculator_enabled.load(Ordering::Acquire),
            "clipboard" => self.clipboard_enabled.load(Ordering::Acquire),
            "files" => self.files_enabled.load(Ordering::Acquire),
            _ => false,
        }
    }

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

    /// Resolves pure in-memory search results (`< 0.5ms`) without spawning tasks,
    /// external CLIs, directory walks, or WASM plugin instances.
    pub fn search_instant_local(
        &self,
        raw_query: &str,
        limit: usize,
        summon_ctx: &SummonContext,
    ) -> Option<QueryResponse> {
        instant::search_instant_local(self, raw_query, limit, summon_ctx)
    }

    /// Reports whether `raw_query` still needs a debounced async Tier-2 query.
    pub fn needs_async_tier2(&self, raw_query: &str, limit: usize) -> bool {
        instant::needs_async_tier2(self, raw_query, limit)
    }

    pub async fn search(&self, raw_query: &str, limit: usize) -> QueryResponse {
        self.search_with_context(raw_query, limit, &SummonContext::default())
            .await
    }

    pub async fn search_with_context(
        &self,
        raw_query: &str,
        limit: usize,
        summon_ctx: &SummonContext,
    ) -> QueryResponse {
        search::search_with_context(self, raw_query, limit, summon_ctx).await
    }

    pub fn record_activation(&self, raw_query: &str, item_id: &str) {
        let (parsed, _) = self.parse_query(raw_query, 0, 1);
        self.frecency.record(&scoped_latch_key(&parsed), item_id);
    }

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

    pub fn reload_apps(&self) {
        *write_apps(&self.apps) = AppIndex::scan_system();
    }

    pub fn cancel_active_search(&self) {
        if let Some(previous) = self
            .active_cancel
            .lock()
            .expect("spark-engine active_cancel mutex poisoned")
            .take()
        {
            previous.cancel();
        }
    }

    pub fn plugin_triggers(&self) -> Vec<PluginTriggerMeta> {
        self.plugins.static_triggers()
    }

    pub fn cached_plugin_triggers(&self) -> Arc<Vec<PluginTriggerMeta>> {
        self.plugins.cached_static_triggers()
    }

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
            return (Some(badge.keyword.clone()), terms, Some(badge));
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
        if let Some(previous) = self
            .active_cancel
            .lock()
            .expect("spark-engine active_cancel mutex poisoned")
            .replace(cancel)
        {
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

pub(super) fn scoped_latch_key(context: &QueryContext) -> String {
    let terms = context.terms.trim().to_lowercase();
    match context.trigger.as_deref().map(str::trim) {
        Some(trigger) if !trigger.is_empty() && !terms.is_empty() => {
            format!("{}:{terms}", trigger.to_lowercase())
        }
        _ => terms,
    }
}

pub(super) fn default_spark_config_dir() -> PathBuf {
    if let Ok(override_dir) = std::env::var("SPARK_CONFIG_DIR")
        && !override_dir.trim().is_empty()
    {
        return PathBuf::from(override_dir);
    }
    dirs::config_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("spark")
}

fn default_engine_config_dir() -> PathBuf {
    if let Ok(override_dir) = std::env::var("SPARK_CONFIG_DIR")
        && !override_dir.trim().is_empty()
    {
        return PathBuf::from(override_dir);
    }
    if cfg!(test) {
        return std::env::temp_dir().join("spark-test-nonexistent-config");
    }
    default_spark_config_dir()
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
