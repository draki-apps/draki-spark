//! Wasmtime component runtime for data-only plugins.
//!
//! Plugins stay unloaded until a query routes to them. Each query runs on its own store so a slow
//! guest cannot block its siblings or the UI thread.

use std::collections::HashMap;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicUsize};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use spark_core::{
    ActiveContext, AsyncClose, AsyncPluginProvider, PluginActionOutcome, PluginTriggerMeta,
    QueryContext, SearchItem, TaskScope,
};
use tokio::sync::{Notify, OnceCell, Semaphore};
use tokio_util::sync::CancellationToken;
use wasmtime::component::{Linker, ResourceTable};
use wasmtime::{Engine, StoreLimits};

use crate::manifest::{PluginManifest, discover_plugins, load_plugin_path};
use crate::permissions::PermissionGuard;

mod cache;
mod delegate;
mod delegate_context;
mod dispatch;
mod entry;
mod epoch;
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

use entry::{PluginEntry, entry_enabled};
use providers::override_key;
use setup::{
    build_engine, build_http, build_linker, build_loopback_http, current_os, lock, prepare_dir,
};

wasmtime::component::bindgen!({
    path: "wit",
    world: "spark-plugin",
    imports: { default: async | trappable },
});

const QUERY_TIMEOUT: Duration = Duration::from_secs(4);
const EXECUTE_TIMEOUT: Duration = Duration::from_secs(30);
const INTERACTIVE_EXECUTE_TIMEOUT: Duration = Duration::from_secs(120);
const EPOCH_INTERVAL: Duration = Duration::from_millis(25);
const MAX_HTTP_BODY: usize = 1024 * 1024;
const MAX_CONCURRENT_WASM_CALLS: usize = 16;
const MAX_CONCURRENT_COMPILES: usize = 4;

pub struct WasmPluginHost {
    inner: Arc<HostInner>,
    scope: TaskScope,
}

struct HostInner {
    engine: Engine,
    linker: Linker<StoreState>,
    http: reqwest::Client,
    http_loopback: reqwest::Client,
    wasm_permits: Semaphore,
    compile_permits: Semaphore,
    plugins: Mutex<Vec<Arc<PluginEntry>>>,
    user_overrides: Mutex<HashMap<String, bool>>,
    triggers_cache: Mutex<Option<Arc<Vec<PluginTriggerMeta>>>>,
    components: Mutex<HashMap<PathBuf, cache::CompileCell>>,
    compiles: AtomicUsize,
    active_stores: AtomicUsize,
    epoch_running: AtomicBool,
    epoch_ticks: AtomicUsize,
    epoch_wake: Notify,
    epoch_idle: Notify,
    preview_cache: Mutex<Option<Arc<spark_preview::PreviewRegistry>>>,
    ocr_cache: Mutex<Option<Arc<spark_cap_media::ocr::OcrRegistry>>>,
    runtime_handle: Mutex<Option<tokio::runtime::Handle>>,
    data_dir: PathBuf,
    cache_dir: PathBuf,
    config_dir: Mutex<PathBuf>,
    active_context: Mutex<ActiveContext>,
    active_browser_tab: Mutex<Option<spark_cap_browser::ActiveBrowserTab>>,
    kv: Mutex<HashMap<String, Arc<kv::PluginKvBucket>>>,
    scope_token: CancellationToken,
    /// Host-lifetime tasks that must outlive a single query, such as shared plugin compiles.
    tasks: TaskScope,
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
    http_loopback: reqwest::Client,
    host: Arc<HostInner>,
    call_ctx: store::CallContext,
    _epoch_lease: epoch::EpochLease,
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
        let http_loopback = build_loopback_http()?;
        let mut components: HashMap<PathBuf, cache::CompileCell> = HashMap::new();
        let plugins = discover_plugins(&plugin_dirs)
            .into_iter()
            .map(|record| {
                let cell = Arc::clone(
                    components
                        .entry(record.wasm_path.clone())
                        .or_insert_with(|| Arc::new(OnceCell::new())),
                );
                Arc::new(PluginEntry::from_record(record, cell))
            })
            .collect();
        let scope = TaskScope::new();
        let inner = Arc::new(HostInner {
            engine,
            linker,
            http,
            http_loopback,
            wasm_permits: Semaphore::new(MAX_CONCURRENT_WASM_CALLS),
            compile_permits: Semaphore::new(MAX_CONCURRENT_COMPILES),
            plugins: Mutex::new(plugins),
            user_overrides: Mutex::new(HashMap::new()),
            triggers_cache: Mutex::new(None),
            components: Mutex::new(components),
            compiles: AtomicUsize::new(0),
            active_stores: AtomicUsize::new(0),
            epoch_running: AtomicBool::new(false),
            epoch_ticks: AtomicUsize::new(0),
            epoch_wake: Notify::new(),
            epoch_idle: Notify::new(),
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
        let host = Self { inner, scope };
        host.arm_epoch();
        Ok(host)
    }

    pub fn register_plugin_dir(&self, manifest_path: &Path) -> anyhow::Result<()> {
        let record = load_plugin_path(manifest_path).map_err(anyhow::Error::msg)?;
        let cell = {
            let mut map = lock(&self.inner.components);
            let fresh = Arc::new(OnceCell::new());
            map.insert(record.wasm_path.clone(), Arc::clone(&fresh));
            fresh
        };
        let entry = Arc::new(PluginEntry::from_record(record, cell));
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
        let os = current_os();
        lock(&self.inner.plugins)
            .iter()
            .find(|entry| entry.id_key == key)
            .map(|entry| entry.is_default_enabled_on(os))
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
            .flat_map(|entry| entry.trigger_metas.iter().cloned())
            .collect()
    }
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
mod concurrency_tests;
#[cfg(test)]
mod guard_tests;
#[cfg(test)]
mod tests;
