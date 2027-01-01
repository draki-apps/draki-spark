//! Wasmtime component runtime for data-only plugins.
//!
//! Plugins stay unloaded until a query routes to them. Each query runs on its own store so a slow
//! guest cannot block its siblings or the UI thread.

use std::collections::{BTreeMap, HashMap};
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use spark_core::{
    AsyncClose, AsyncPluginProvider, PluginActionOutcome, PluginTriggerMeta, QueryContext,
    SearchItem, TaskScope,
};
use tokio_util::sync::CancellationToken;
use wasmtime::component::{Component, Linker, ResourceTable};
use wasmtime::{Engine, StoreLimits};

use crate::manifest::{PluginManifest, PluginRecord, discover_plugins, load_plugin_path};
use crate::permissions::PermissionGuard;

mod dispatch;
mod http;
mod kv;
mod setup;

use dispatch::epoch_pump;
use setup::{
    build_engine, build_http, build_linker, lock, memory_limit_bytes, prepare_dir, trigger_matches,
};

wasmtime::component::bindgen!({
    path: "wit",
    world: "spark-plugin",
    imports: { default: async | trappable },
});

const QUERY_TIMEOUT: Duration = Duration::from_secs(4);
const EPOCH_INTERVAL: Duration = Duration::from_millis(100);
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
    plugins: Mutex<Vec<PluginEntry>>,
    disabled_ids: Mutex<std::collections::HashSet<String>>,
    components: Mutex<HashMap<PathBuf, Component>>,
    data_dir: PathBuf,
    kv: Mutex<HashMap<String, BTreeMap<String, String>>>,
    scope_token: CancellationToken,
}

#[derive(Clone)]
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
            .map(PluginEntry::from_record)
            .collect();
        let scope = TaskScope::new();
        let inner = Arc::new(HostInner {
            engine,
            linker,
            http,
            plugins: Mutex::new(plugins),
            disabled_ids: Mutex::new(std::collections::HashSet::new()),
            components: Mutex::new(HashMap::new()),
            data_dir,
            kv: Mutex::new(HashMap::new()),
            scope_token: scope.token(),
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
        let entry = PluginEntry::from_record(record);
        let mut plugins = lock(&self.inner.plugins);
        if let Some(existing) = plugins
            .iter_mut()
            .find(|item| item.record.manifest.id == entry.record.manifest.id)
        {
            *existing = entry;
        } else {
            plugins.push(entry);
        }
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

    pub fn set_plugin_kv(&self, plugin_id: &str, key: &str, value: &str) -> anyhow::Result<()> {
        self.inner
            .kv_set(plugin_id, key, value)
            .map_err(anyhow::Error::msg)
    }

    pub fn is_enabled(&self, plugin_id: &str) -> bool {
        let key = plugin_id.trim().to_ascii_lowercase();
        !lock(&self.inner.disabled_ids).contains(&key)
    }

    pub fn set_enabled(&self, plugin_id: &str, enabled: bool) {
        let key = plugin_id.trim().to_ascii_lowercase();
        let mut disabled = lock(&self.inner.disabled_ids);
        if enabled {
            disabled.remove(&key);
        } else {
            disabled.insert(key);
        }
    }

    fn arm_epoch(&self) {
        if tokio::runtime::Handle::try_current().is_err() {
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
                _ = epoch_pump(engine) => {}
            }
        });
    }

    fn matching(&self, ctx: &QueryContext) -> Vec<PluginEntry> {
        let disabled = lock(&self.inner.disabled_ids).clone();
        lock(&self.inner.plugins)
            .iter()
            .filter(|entry| !disabled.contains(&entry.record.manifest.id.to_ascii_lowercase()))
            .filter(|entry| trigger_matches(&entry.record.manifest, ctx.trigger.as_deref()))
            .cloned()
            .collect()
    }

    fn find_plugin(&self, plugin_id: &str) -> Option<PluginEntry> {
        lock(&self.inner.plugins)
            .iter()
            .find(|entry| entry.record.manifest.id.eq_ignore_ascii_case(plugin_id))
            .cloned()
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
        let disabled = lock(&self.inner.disabled_ids).clone();
        self.loaded_manifests()
            .iter()
            .filter(|manifest| !disabled.contains(&manifest.id.to_ascii_lowercase()))
            .flat_map(PluginManifest::to_trigger_metas)
            .collect()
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
