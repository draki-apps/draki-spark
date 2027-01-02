//! Wasmtime component runtime for data-only plugins.
//!
//! Plugins stay unloaded until a query routes to them. Each query runs on its own store so a slow
//! guest cannot block its siblings or the UI thread.

use std::collections::{BTreeMap, HashMap};
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use spark_core::{
    ActiveContext, AsyncClose, AsyncPluginProvider, PluginActionOutcome, PluginTriggerMeta,
    QueryContext, SearchItem, TaskScope,
};
use tokio_util::sync::CancellationToken;
use wasmtime::component::{Linker, ResourceTable};
use wasmtime::{Engine, StoreLimits};

use crate::manifest::{PluginManifest, PluginRecord, discover_plugins, load_plugin_path};
use crate::permissions::PermissionGuard;

mod cache;
mod delegate;
mod delegate_context;
mod dispatch;
mod host;
mod host_ax;
mod host_browser;
mod host_context;
mod host_exec;
mod host_fs;
mod host_media;
mod host_secrets;
mod http;
mod invoke;
mod kv;
mod mapping;
mod os_perms;
mod providers;
mod setup;
mod store;

use providers::override_key;
use setup::{
    build_engine, build_http, build_linker, current_os, lock, memory_limit_bytes, prepare_dir,
};

wasmtime::component::bindgen!({
    path: "wit",
    world: "spark-plugin",
    imports: { default: async | trappable },
});

const QUERY_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(4);
const EXECUTE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);
const INTERACTIVE_EXECUTE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(120);
const EPOCH_INTERVAL: std::time::Duration = std::time::Duration::from_millis(100);
const MAX_HTTP_BODY: usize = 1024 * 1024;

pub struct WasmPluginHost {
    inner: Arc<HostInner>,
    scope: TaskScope,
    epoch_started: AtomicBool,
}

struct HostInner {
    engine: Engine,
    linker: Linker<StoreState>,
    http: reqwest::Client,
    plugins: Mutex<Vec<Arc<PluginEntry>>>,
    user_overrides: Mutex<HashMap<String, bool>>,
    triggers_cache: Mutex<Option<Arc<Vec<PluginTriggerMeta>>>>,
    components: Mutex<HashMap<PathBuf, Arc<tokio::sync::OnceCell<cache::CompiledPlugin>>>>,
    compiles: AtomicUsize,
    preview_cache: Mutex<Option<Arc<spark_preview::PreviewRegistry>>>,
    ocr_cache: Mutex<Option<Arc<spark_cap_media::ocr::OcrRegistry>>>,
    runtime_handle: Mutex<Option<tokio::runtime::Handle>>,
    data_dir: PathBuf,
    cache_dir: PathBuf,
    config_dir: Mutex<PathBuf>,
    active_context: Mutex<ActiveContext>,
    active_browser_tab: Mutex<Option<spark_cap_browser::ActiveBrowserTab>>,
    kv: Mutex<HashMap<String, BTreeMap<String, String>>>,
    scope_token: CancellationToken,
    /// Host-lifetime tasks that must outlive a single query, such as shared plugin compiles.
    tasks: TaskScope,
}

struct PluginEntry {
    record: PluginRecord,
    guard: PermissionGuard,
    memory_bytes: usize,
}

struct StoreState {
    wasi: wasmtime_wasi::WasiCtx,
    table: ResourceTable,
    limits: StoreLimits,
    guard: PermissionGuard,
    cancel: CancellationToken,
    scope_cancel: CancellationToken,
    plugin_id: String,
    http: reqwest::Client,
    host: Arc<HostInner>,
    call_ctx: store::CallContext,
}

impl PluginEntry {
    fn from_record(record: PluginRecord) -> Self {
        let memory_bytes = memory_limit_bytes(record.manifest.permissions.max_memory_mb);
        let guard = record.manifest.permission_guard();
        Self {
            record,
            guard,
            memory_bytes,
        }
    }
}

impl WasmPluginHost {
    pub fn new(
        plugin_dirs: Vec<PathBuf>,
        cache_dir: PathBuf,
        data_dir: PathBuf,
    ) -> anyhow::Result<Self> {
        let cache_dir = prepare_dir(cache_dir)?;
        let data_dir = prepare_dir(data_dir)?;
        let engine = build_engine(&cache_dir)?;
        let linker = build_linker(&engine)?;
        let http = build_http()?;
        let plugins = discover_plugins(&plugin_dirs)
            .into_iter()
            .map(|record| Arc::new(PluginEntry::from_record(record)))
            .collect();
        let scope = TaskScope::new();
        let inner = Arc::new(HostInner {
            engine,
            linker,
            http,
            plugins: Mutex::new(plugins),
            user_overrides: Mutex::new(HashMap::new()),
            triggers_cache: Mutex::new(None),
            components: Mutex::new(HashMap::new()),
            compiles: AtomicUsize::new(0),
            preview_cache: Mutex::new(None),
            ocr_cache: Mutex::new(None),
            runtime_handle: Mutex::new(tokio::runtime::Handle::try_current().ok()),
            cache_dir: cache_dir.clone(),
            config_dir: Mutex::new(data_dir.clone()),
            active_context: Mutex::new(empty_context()),
            active_browser_tab: Mutex::new(None),
            data_dir,
            kv: Mutex::new(HashMap::new()),
            scope_token: scope.token(),
            tasks: scope.clone(),
        });
        let host = Self {
            inner,
            scope,
            epoch_started: AtomicBool::new(false),
        };
        host.arm_epoch();
        Ok(host)
    }

    pub fn register_plugin_dir(&self, manifest_path: &Path) -> anyhow::Result<()> {
        let record = load_plugin_path(manifest_path).map_err(anyhow::Error::msg)?;
        lock(&self.inner.components).remove(&record.wasm_path);
        let entry = Arc::new(PluginEntry::from_record(record));
        {
            let mut plugins = lock(&self.inner.plugins);
            if let Some(existing) = plugins
                .iter_mut()
                .find(|item| item.record.manifest.id == entry.record.manifest.id)
            {
                *existing = entry;
            } else {
                plugins.push(entry);
            }
        }
        self.inner.invalidate_registries();
        Ok(())
    }

    pub fn loaded_manifests(&self) -> Vec<PluginManifest> {
        let mut manifests: Vec<_> = lock(&self.inner.plugins)
            .iter()
            .map(|entry| entry.record.manifest.clone())
            .collect();
        manifests.sort_by(|left, right| left.id.cmp(&right.id));
        manifests
    }

    /// Shared cached static triggers computed in O(P) and invalidated on plugin mutations.
    pub fn cached_static_triggers(&self) -> Arc<Vec<PluginTriggerMeta>> {
        self.inner.cached_static_triggers()
    }

    pub fn set_plugin_kv(&self, plugin_id: &str, key: &str, value: &str) -> anyhow::Result<()> {
        self.inner
            .kv_set(plugin_id, key, value)
            .map_err(anyhow::Error::msg)
    }

    pub fn is_enabled(&self, plugin_id: &str) -> bool {
        let key = override_key(plugin_id);
        if let Some(enabled) = lock(&self.inner.user_overrides).get(&key).copied() {
            return enabled;
        }
        lock(&self.inner.plugins)
            .iter()
            .find(|entry| override_key(&entry.record.manifest.id) == key)
            .map(|entry| entry.record.manifest.is_enabled_by_default_on(current_os()))
            .unwrap_or(true)
    }

    pub fn set_enabled(&self, plugin_id: &str, enabled: bool) {
        lock(&self.inner.user_overrides).insert(override_key(plugin_id), enabled);
        self.inner.invalidate_registries();
    }

    pub fn clear_override(&self, plugin_id: &str) {
        lock(&self.inner.user_overrides).remove(&override_key(plugin_id));
        self.inner.invalidate_registries();
    }

    pub fn user_overrides_snapshot(&self) -> HashMap<String, bool> {
        lock(&self.inner.user_overrides).clone()
    }

    pub fn set_active_context(&self, ctx: ActiveContext) {
        *lock(&self.inner.active_context) = ctx;
    }

    pub fn set_active_browser_tab(&self, tab: Option<spark_cap_browser::ActiveBrowserTab>) {
        *lock(&self.inner.active_browser_tab) = tab;
    }

    pub fn set_config_dir(&self, dir: PathBuf) {
        let prepared = prepare_dir(dir.clone()).unwrap_or(dir);
        *lock(&self.inner.config_dir) = prepared;
    }

    fn arm_epoch(&self) {
        if let Ok(handle) = tokio::runtime::Handle::try_current() {
            *lock(&self.inner.runtime_handle) = Some(handle);
        } else {
            return;
        }
        if self.epoch_started.swap(true, Ordering::SeqCst) {
            return;
        }
        let engine = self.inner.engine.clone();
        let shutdown = self.scope.token();
        self.scope.spawn(async move {
            tokio::select! {
                biased;
                _ = shutdown.cancelled() => {}
                _ = dispatch::epoch_pump(engine) => {}
            }
        });
    }

    fn matching(&self, ctx: &QueryContext) -> Vec<Arc<PluginEntry>> {
        self.inner.matching(ctx)
    }

    fn find_plugin(&self, plugin_id: &str) -> Option<Arc<PluginEntry>> {
        self.inner.find_entry(plugin_id)
    }
}

impl HostInner {
    pub(super) fn cached_static_triggers(&self) -> Arc<Vec<PluginTriggerMeta>> {
        if spark_core::bdd_fixture::active()
            .and_then(|fixture| fixture.host_os())
            .is_some()
        {
            return Arc::new(self.compute_static_triggers());
        }
        if let Some(cached) = lock(&self.triggers_cache).as_ref() {
            return Arc::clone(cached);
        }
        let built = Arc::new(self.compute_static_triggers());
        let mut slot = lock(&self.triggers_cache);
        if let Some(cached) = slot.as_ref() {
            return Arc::clone(cached);
        }
        *slot = Some(Arc::clone(&built));
        built
    }

    fn compute_static_triggers(&self) -> Vec<PluginTriggerMeta> {
        let os = current_os();
        let mut enabled: Vec<Arc<PluginEntry>> = {
            let plugins = lock(&self.plugins);
            let overrides = lock(&self.user_overrides);
            plugins
                .iter()
                .filter(|entry| entry_enabled(entry, &overrides, os))
                .cloned()
                .collect()
        };
        enabled.sort_by(|left, right| left.record.manifest.id.cmp(&right.record.manifest.id));
        enabled
            .iter()
            .flat_map(|entry| entry.record.manifest.to_trigger_metas())
            .collect()
    }
}

fn entry_enabled(entry: &PluginEntry, overrides: &HashMap<String, bool>, os: &str) -> bool {
    let key = override_key(&entry.record.manifest.id);
    overrides
        .get(&key)
        .copied()
        .unwrap_or_else(|| entry.record.manifest.is_enabled_by_default_on(os))
}

fn empty_context() -> ActiveContext {
    ActiveContext {
        provider_id: String::new(),
        source_app: String::new(),
        source_bundle_id: String::new(),
        source_pid: None,
        active_dir: None,
        selected_files: Vec::new(),
    }
}

impl Drop for WasmPluginHost {
    fn drop(&mut self) {
        self.scope.cancel();
    }
}

impl AsyncClose for WasmPluginHost {
    fn close(&self) -> impl Future<Output = ()> + Send {
        let scope = self.scope.clone();
        async move {
            scope.close().await;
        }
    }
}

impl AsyncPluginProvider for WasmPluginHost {
    fn static_triggers(&self) -> Vec<PluginTriggerMeta> {
        (*self.cached_static_triggers()).clone()
    }

    fn cached_static_triggers(&self) -> Arc<Vec<PluginTriggerMeta>> {
        self.inner.cached_static_triggers()
    }

    fn query<'a>(
        &'a self,
        ctx: QueryContext,
        cancel: CancellationToken,
    ) -> Pin<Box<dyn Future<Output = Vec<SearchItem>> + Send + 'a>> {
        Box::pin(self.query_plugins(ctx, cancel))
    }

    fn execute<'a>(
        &'a self,
        plugin_id: &'a str,
        action_id: &'a str,
        payload: &'a str,
        cancel: CancellationToken,
    ) -> Pin<Box<dyn Future<Output = anyhow::Result<PluginActionOutcome>> + Send + 'a>> {
        Box::pin(self.execute_action(plugin_id, action_id, payload, cancel))
    }
}

#[cfg(test)]
mod cache_tests;
#[cfg(test)]
mod guard_tests;
#[cfg(test)]
mod tests;
