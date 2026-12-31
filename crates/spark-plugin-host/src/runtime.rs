//! Wasmtime component runtime for data-only plugins.
//!
//! Plugins stay unloaded until a query routes to them. Each query runs on its own store so a slow
//! guest cannot block its siblings or the UI thread.

use std::collections::{BTreeMap, HashMap};
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use anyhow::Context;
use spark_core::{
    AsyncClose, AsyncPluginProvider, ItemAction as CoreAction, ItemKind, NamedAction,
    PluginActionOutcome, PluginTriggerMeta, QueryContext, SearchItem, TaskScope,
};
use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;
use wasmtime::component::{Component, HasSelf, Linker, ResourceTable};
use wasmtime::{Engine, Store, StoreLimits, StoreLimitsBuilder};

use crate::manifest::{PluginManifest, PluginRecord, discover_plugins, load_plugin_path};
use crate::permissions::PermissionGuard;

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

    async fn query_plugins(&self, ctx: QueryContext, cancel: CancellationToken) -> Vec<SearchItem> {
        if cancel.is_cancelled() || self.scope.is_cancelled() {
            return Vec::new();
        }
        self.arm_epoch();
        let matched = self.matching(&ctx);
        if matched.is_empty() {
            return Vec::new();
        }
        let mut tasks = JoinSet::new();
        for entry in matched {
            let inner = Arc::clone(&self.inner);
            let task_cancel = cancel.clone();
            let scope_cancel = self.scope.token();
            let task_ctx = ctx.clone();
            tasks.spawn(async move {
                let invoke_cancel = task_cancel.clone();
                tokio::select! {
                    biased;
                    _ = task_cancel.cancelled() => Vec::new(),
                    _ = scope_cancel.cancelled() => Vec::new(),
                    result = invoke_query(inner, entry, task_ctx, invoke_cancel) => result,
                }
            });
        }
        let mut items = Vec::new();
        let mut stopped_early = false;
        loop {
            let scope_cancel = self.scope.token();
            tokio::select! {
                biased;
                _ = cancel.cancelled() => {
                    stopped_early = true;
                    break;
                }
                _ = scope_cancel.cancelled() => {
                    stopped_early = true;
                    break;
                }
                joined = tasks.join_next() => {
                    match joined {
                        Some(Ok(batch)) => items.extend(batch),
                        Some(Err(err)) => {
                            eprintln!("spark-plugin-host: plugin task failed: {err}");
                        }
                        None => break,
                    }
                }
            }
        }
        tasks.abort_all();
        if stopped_early || cancel.is_cancelled() || self.scope.is_cancelled() {
            return Vec::new();
        }
        items.sort_by(|left, right| {
            right
                .score
                .cmp(&left.score)
                .then_with(|| left.id.cmp(&right.id))
        });
        if ctx.limit > 0 && items.len() > ctx.limit {
            items.truncate(ctx.limit);
        }
        items
    }

    async fn execute_action(
        &self,
        plugin_id: &str,
        action_id: &str,
        payload: &str,
        cancel: CancellationToken,
    ) -> anyhow::Result<PluginActionOutcome> {
        if cancel.is_cancelled() || self.scope.is_cancelled() {
            anyhow::bail!("canceled");
        }
        self.arm_epoch();
        let Some(entry) = self.find_plugin(plugin_id) else {
            anyhow::bail!("unknown plugin `{plugin_id}`");
        };
        if !self.is_enabled(&entry.record.manifest.id) {
            anyhow::bail!("plugin `{}` is disabled", entry.record.manifest.id);
        }
        let inner = Arc::clone(&self.inner);
        let task_cancel = cancel.clone();
        let scope_cancel = self.scope.token();
        let action_id = action_id.to_string();
        let payload = payload.to_string();
        let mut tasks = JoinSet::new();
        tasks.spawn(async move {
            let invoke_cancel = task_cancel.clone();
            tokio::select! {
                biased;
                _ = task_cancel.cancelled() => Err(anyhow::anyhow!("canceled")),
                _ = scope_cancel.cancelled() => Err(anyhow::anyhow!("canceled")),
                result = invoke_execute(inner, entry, action_id, payload, invoke_cancel) => result,
            }
        });
        let host_cancel = self.scope.token();
        let outcome = tokio::select! {
            biased;
            _ = cancel.cancelled() => Err(anyhow::anyhow!("canceled")),
            _ = host_cancel.cancelled() => Err(anyhow::anyhow!("canceled")),
            joined = tasks.join_next() => match joined {
                Some(Ok(result)) => result,
                Some(Err(err)) => Err(anyhow::anyhow!("plugin task failed: {err}")),
                None => Err(anyhow::anyhow!("plugin task did not run")),
            },
        };
        tasks.abort_all();
        outcome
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

async fn epoch_pump(engine: Engine) {
    let mut ticker = tokio::time::interval(EPOCH_INTERVAL);
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        ticker.tick().await;
        engine.increment_epoch();
    }
}

async fn invoke_query(
    inner: Arc<HostInner>,
    entry: PluginEntry,
    ctx: QueryContext,
    cancel: CancellationToken,
) -> Vec<SearchItem> {
    let component = match inner.load_component(&entry.record.wasm_path).await {
        Ok(component) => component,
        Err(err) => {
            eprintln!("spark-plugin-host: {}: {err:#}", entry.record.manifest.id);
            return Vec::new();
        }
    };
    if cancel.is_cancelled() || inner.scope_token.is_cancelled() {
        return Vec::new();
    }
    let run = run_query_call(&inner, &entry, &component, &ctx, &cancel);
    match tokio::time::timeout(QUERY_TIMEOUT, run).await {
        Ok(Ok(items)) => items,
        Ok(Err(err)) => {
            eprintln!(
                "spark-plugin-host: {} query failed: {err:#}",
                entry.record.manifest.id
            );
            Vec::new()
        }
        Err(_) => {
            eprintln!(
                "spark-plugin-host: {} query timed out",
                entry.record.manifest.id
            );
            Vec::new()
        }
    }
}

async fn run_query_call(
    inner: &Arc<HostInner>,
    entry: &PluginEntry,
    component: &Component,
    ctx: &QueryContext,
    cancel: &CancellationToken,
) -> anyhow::Result<Vec<SearchItem>> {
    let mut store = open_store(inner, entry, cancel);
    let instance = wt(SparkPlugin::instantiate_async(&mut store, component, &inner.linker).await)?;
    let input = query_input(ctx);
    let (output,) = wt(instance
        .func_query()
        .call_async(&mut store, (&input,))
        .await)?;
    let items = output.map_err(anyhow::Error::msg)?;
    let plugin_id = entry.record.manifest.id.as_str();
    Ok(items
        .into_iter()
        .map(|item| map_result(plugin_id, item))
        .collect())
}

async fn invoke_execute(
    inner: Arc<HostInner>,
    entry: PluginEntry,
    action_id: String,
    payload: String,
    cancel: CancellationToken,
) -> anyhow::Result<PluginActionOutcome> {
    let component = inner.load_component(&entry.record.wasm_path).await?;
    if cancel.is_cancelled() || inner.scope_token.is_cancelled() {
        anyhow::bail!("canceled");
    }
    let run = run_execute_call(&inner, &entry, &component, &action_id, &payload, &cancel);
    match tokio::time::timeout(QUERY_TIMEOUT, run).await {
        Ok(result) => result,
        Err(_) => anyhow::bail!("{} execute timed out", entry.record.manifest.id),
    }
}

async fn run_execute_call(
    inner: &Arc<HostInner>,
    entry: &PluginEntry,
    component: &Component,
    action_id: &str,
    payload: &str,
    cancel: &CancellationToken,
) -> anyhow::Result<PluginActionOutcome> {
    let mut store = open_store(inner, entry, cancel);
    let instance = wt(SparkPlugin::instantiate_async(&mut store, component, &inner.linker).await)?;
    let (output,) = wt(instance
        .func_execute()
        .call_async(&mut store, (action_id, payload))
        .await)?;
    output.map(map_outcome).map_err(anyhow::Error::msg)
}

fn open_store(
    inner: &Arc<HostInner>,
    entry: &PluginEntry,
    cancel: &CancellationToken,
) -> Store<StoreState> {
    let state = StoreState {
        wasi: empty_wasi(),
        table: ResourceTable::new(),
        limits: store_limits(entry.memory_bytes),
        guard: entry.guard.clone(),
        cancel: cancel.clone(),
        scope_cancel: inner.scope_token.clone(),
        plugin_id: entry.record.manifest.id.clone(),
        http: inner.http.clone(),
        host: Arc::clone(inner),
    };
    let mut store = Store::new(&inner.engine, state);
    store.limiter(|state| &mut state.limits);
    store.epoch_deadline_async_yield_and_update(1);
    store.set_epoch_deadline(1);
    store
}

fn query_input(ctx: &QueryContext) -> draki::spark_plugin::types::QueryInput {
    draki::spark_plugin::types::QueryInput {
        raw_query: ctx.raw_query.clone(),
        trigger: ctx.trigger.clone(),
        terms: ctx.terms.clone(),
        limit: u32::try_from(ctx.limit).unwrap_or(u32::MAX),
    }
}

fn map_result(plugin_id: &str, item: draki::spark_plugin::types::ResultItem) -> SearchItem {
    SearchItem {
        id: format!("{plugin_id}:{}", item.id),
        title: item.title,
        subtitle: item.subtitle,
        kind: ItemKind::Plugin,
        icon_key: item.icon_key,
        path: item.path,
        preview_text: item.preview_text,
        badge: item.badge,
        autocomplete: item.autocomplete,
        score: item.score,
        primary_action: map_action(plugin_id, &item.primary_action),
        secondary_actions: item
            .secondary_actions
            .iter()
            .map(|action| NamedAction {
                id: action.id.clone(),
                label: action.label.clone(),
                shortcut_hint: action.shortcut_hint.clone(),
                icon_key: action_icon_key(action.kind),
                action: map_action(plugin_id, action),
            })
            .collect(),

        control: None,
    }
}

fn action_icon_key(kind: draki::spark_plugin::types::ActionKind) -> Option<String> {
    match kind {
        draki::spark_plugin::types::ActionKind::RevealInFinder => Some("finder".to_owned()),
        draki::spark_plugin::types::ActionKind::CopyText
        | draki::spark_plugin::types::ActionKind::CopyPath => Some("copy".to_owned()),
        draki::spark_plugin::types::ActionKind::OpenPath => Some("folder".to_owned()),
        draki::spark_plugin::types::ActionKind::OpenUrl
        | draki::spark_plugin::types::ActionKind::CompleteQuery
        | draki::spark_plugin::types::ActionKind::PluginExecute => None,
    }
}

fn map_action(plugin_id: &str, action: &draki::spark_plugin::types::ItemAction) -> CoreAction {
    let target = action.target.clone();
    match action.kind {
        draki::spark_plugin::types::ActionKind::OpenUrl => CoreAction::OpenUrl { url: target },
        draki::spark_plugin::types::ActionKind::CopyText => CoreAction::CopyText { text: target },
        draki::spark_plugin::types::ActionKind::CopyPath => CoreAction::CopyPath { path: target },
        draki::spark_plugin::types::ActionKind::RevealInFinder => {
            CoreAction::RevealInFinder { path: target }
        }
        draki::spark_plugin::types::ActionKind::OpenPath => CoreAction::OpenPath { path: target },
        draki::spark_plugin::types::ActionKind::CompleteQuery => {
            CoreAction::CompleteQuery { query: target }
        }
        draki::spark_plugin::types::ActionKind::PluginExecute => CoreAction::ExecutePlugin {
            plugin_id: plugin_id.to_string(),
            action_id: action.id.clone(),
            payload: target,
        },
    }
}

fn map_outcome(outcome: draki::spark_plugin::types::ActionOutcome) -> PluginActionOutcome {
    PluginActionOutcome {
        close_launcher: outcome.close_launcher,
        toast: outcome.toast,
        copy_text: outcome.copy_text,
        open_url: outcome.open_url,
        replace_query: outcome.replace_query,

        refresh_results: false,
    }
}

impl wasmtime_wasi::WasiView for StoreState {
    fn ctx(&mut self) -> wasmtime_wasi::WasiCtxView<'_> {
        wasmtime_wasi::WasiCtxView {
            ctx: &mut self.wasi,
            table: &mut self.table,
        }
    }
}

impl draki::spark_plugin::types::Host for StoreState {}

impl draki::spark_plugin::host::Host for StoreState {
    async fn is_canceled(&mut self) -> wasmtime::Result<bool> {
        Ok(self.cancel.is_cancelled() || self.scope_cancel.is_cancelled())
    }

    async fn http_fetch(
        &mut self,
        req: draki::spark_plugin::types::HttpRequest,
    ) -> wasmtime::Result<Result<draki::spark_plugin::types::HttpResponse, String>> {
        Ok(self.perform_http(req).await)
    }

    async fn kv_get(&mut self, key: String) -> wasmtime::Result<Option<String>> {
        Ok(self.host.kv_get(&self.plugin_id, &key))
    }

    async fn kv_set(&mut self, key: String, value: String) -> wasmtime::Result<Result<(), String>> {
        Ok(self.host.kv_set(&self.plugin_id, &key, &value))
    }

    async fn log(&mut self, level: String, message: String) -> wasmtime::Result<()> {
        let message = truncate_chars(&message, 2_000);
        eprintln!("spark-plugin[{}] {level}: {message}", self.plugin_id);
        Ok(())
    }
}

impl StoreState {
    async fn perform_http(
        &mut self,
        req: draki::spark_plugin::types::HttpRequest,
    ) -> Result<draki::spark_plugin::types::HttpResponse, String> {
        if self.cancel.is_cancelled() || self.scope_cancel.is_cancelled() {
            return Err("canceled".to_string());
        }
        let url = self
            .guard
            .check_http_url(&req.url)
            .map_err(|err| err.to_string())?;
        let method = reqwest::Method::from_bytes(req.method.as_bytes())
            .map_err(|_| format!("unsupported method `{}`", req.method))?;
        if !allowed_method(&method) {
            return Err(format!("method `{}` is not allowed", req.method));
        }
        let timeout_ms = req.timeout_ms.unwrap_or(4_000).clamp(1, 4_000);
        let mut builder = self
            .http
            .request(method, url)
            .timeout(Duration::from_millis(u64::from(timeout_ms)));
        for header in req.headers.into_iter().take(40) {
            if usable_header(&header.name, &header.value) {
                builder = builder.header(header.name, header.value);
            }
        }
        if let Some(body) = req.body {
            if body.len() > MAX_HTTP_BODY {
                return Err("request body exceeds 1 MiB".to_string());
            }
            builder = builder.body(body);
        }
        let cancel = self.cancel.clone();
        let scope_cancel = self.scope_cancel.clone();
        let response = tokio::select! {
            biased;
            _ = cancel.cancelled() => return Err("canceled".to_string()),
            _ = scope_cancel.cancelled() => return Err("canceled".to_string()),
            response = builder.send() => response,
        };
        let response = response.map_err(|err| err.to_string())?;
        let status = response.status().as_u16();
        let headers = response_headers(response.headers());
        let body = read_body(response).await?;
        Ok(draki::spark_plugin::types::HttpResponse {
            status,
            headers,
            body,
        })
    }
}

fn allowed_method(method: &reqwest::Method) -> bool {
    method == reqwest::Method::GET
        || method == reqwest::Method::HEAD
        || method == reqwest::Method::POST
        || method == reqwest::Method::PUT
        || method == reqwest::Method::PATCH
        || method == reqwest::Method::DELETE
}

fn usable_header(name: &str, value: &str) -> bool {
    !name.is_empty()
        && name.len() <= 128
        && value.len() <= 8 * 1024
        && name
            .bytes()
            .all(|byte| byte.is_ascii_graphic() && byte != b':')
        && !value.bytes().any(|byte| byte == b'\r' || byte == b'\n')
        && !is_blocked_header(name)
}

fn is_blocked_header(name: &str) -> bool {
    matches!(
        name.to_ascii_lowercase().as_str(),
        "host"
            | "content-length"
            | "transfer-encoding"
            | "connection"
            | "keep-alive"
            | "upgrade"
            | "proxy-authorization"
            | "te"
            | "trailer"
    )
}

fn response_headers(
    headers: &reqwest::header::HeaderMap,
) -> Vec<draki::spark_plugin::types::HttpHeader> {
    headers
        .iter()
        .take(64)
        .filter_map(|(name, value)| {
            let value = value.to_str().ok()?;
            if value.len() > 8 * 1024 {
                return None;
            }
            Some(draki::spark_plugin::types::HttpHeader {
                name: name.to_string(),
                value: value.to_string(),
            })
        })
        .collect()
}

async fn read_body(mut response: reqwest::Response) -> Result<Vec<u8>, String> {
    if response
        .content_length()
        .is_some_and(|len| len > MAX_HTTP_BODY as u64)
    {
        return Err("response body exceeds 1 MiB".to_string());
    }
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|err| err.to_string())? {
        if body.len() >= MAX_HTTP_BODY {
            break;
        }
        let room = MAX_HTTP_BODY - body.len();
        if chunk.len() > room {
            body.extend_from_slice(&chunk[..room]);
            break;
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

impl HostInner {
    async fn load_component(&self, path: &Path) -> anyhow::Result<Component> {
        if let Some(cached) = lock(&self.components).get(path).cloned() {
            return Ok(cached);
        }
        let engine = self.engine.clone();
        let wasm_path = path.to_path_buf();
        let component = tokio::task::spawn_blocking(move || -> anyhow::Result<Component> {
            let bytes = std::fs::read(&wasm_path)
                .with_context(|| format!("read wasm {}", wasm_path.display()))?;
            Component::from_binary(&engine, &bytes)
                .map_err(|err| anyhow::anyhow!("compile {}: {err:#}", wasm_path.display()))
        })
        .await
        .context("wasm compile task failed")??;
        lock(&self.components).insert(path.to_path_buf(), component.clone());
        Ok(component)
    }

    fn kv_get(&self, plugin_id: &str, key: &str) -> Option<String> {
        let id = sanitize_id(plugin_id);
        let path = self.kv_path(&id);
        let mut guard = lock(&self.kv);
        if !guard.contains_key(&id) {
            guard.insert(id.clone(), read_kv_file(&path));
        }
        guard.get(&id)?.get(key).cloned()
    }

    fn kv_set(&self, plugin_id: &str, key: &str, value: &str) -> Result<(), String> {
        if key.len() > 1_024 || value.len() > 65_536 {
            return Err("kv entry is too large".to_string());
        }
        let id = sanitize_id(plugin_id);
        let path = self.kv_path(&id);
        let snapshot = {
            let mut guard = lock(&self.kv);
            if !guard.contains_key(&id) {
                guard.insert(id.clone(), read_kv_file(&path));
            }
            let Some(map) = guard.get_mut(&id) else {
                return Err("kv map missing".to_string());
            };
            map.insert(key.to_string(), value.to_string());
            map.clone()
        };
        write_kv_file(&path, &snapshot)
    }

    fn kv_path(&self, plugin_id: &str) -> PathBuf {
        self.data_dir.join(plugin_id).join("kv.json")
    }
}

fn read_kv_file(path: &Path) -> BTreeMap<String, String> {
    let Ok(bytes) = std::fs::read(path) else {
        return BTreeMap::new();
    };
    serde_json::from_slice(&bytes).unwrap_or_default()
}

fn write_kv_file(path: &Path, snapshot: &BTreeMap<String, String>) -> Result<(), String> {
    if let Some(parent) = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        std::fs::create_dir_all(parent).map_err(|err| err.to_string())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(parent, std::fs::Permissions::from_mode(0o700))
                .map_err(|err| err.to_string())?;
        }
    }
    let body = serde_json::to_vec_pretty(snapshot).map_err(|err| err.to_string())?;
    let mut file_name = path
        .file_name()
        .ok_or_else(|| format!("kv path has no file name: {}", path.display()))?
        .to_os_string();
    file_name.push(".tmp");
    let temporary = path.with_file_name(file_name);
    if let Err(err) = write_kv_temporary(&temporary, &body) {
        let _ = std::fs::remove_file(&temporary);
        return Err(err);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Err(err) =
            std::fs::set_permissions(&temporary, std::fs::Permissions::from_mode(0o600))
        {
            let _ = std::fs::remove_file(&temporary);
            return Err(err.to_string());
        }
    }
    if let Err(err) = std::fs::rename(&temporary, path) {
        let _ = std::fs::remove_file(&temporary);
        return Err(err.to_string());
    }
    Ok(())
}

fn write_kv_temporary(path: &Path, body: &[u8]) -> Result<(), String> {
    use std::io::Write;
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(path).map_err(|err| err.to_string())?;
    file.write_all(body).map_err(|err| err.to_string())?;
    Ok(())
}

fn sanitize_id(plugin_id: &str) -> String {
    let mut safe = String::with_capacity(plugin_id.len());
    for ch in plugin_id.chars() {
        if ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.') {
            safe.push(ch);
        } else {
            safe.push('_');
        }
    }
    if safe.is_empty() || safe == "." || safe == ".." {
        "plugin".to_string()
    } else {
        safe
    }
}

fn truncate_chars(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_string();
    }
    text.chars().take(max_chars).collect()
}

fn trigger_matches(manifest: &PluginManifest, trigger: Option<&str>) -> bool {
    match trigger {
        None => manifest.global,
        Some(trigger) => {
            let trigger = trigger.trim();
            !trigger.is_empty()
                && (manifest.trigger.eq_ignore_ascii_case(trigger)
                    || manifest.id.eq_ignore_ascii_case(trigger)
                    || manifest
                        .aliases
                        .iter()
                        .any(|alias| alias.trim().eq_ignore_ascii_case(trigger)))
        }
    }
}

fn memory_limit_bytes(max_memory_mb: u64) -> usize {
    let mb = if max_memory_mb == 0 {
        64
    } else {
        max_memory_mb
    };
    usize::try_from(mb.saturating_mul(1024 * 1024)).unwrap_or(usize::MAX)
}

fn store_limits(memory_bytes: usize) -> StoreLimits {
    // `instances(2)` cannot instantiate a wasip2 component (`instance count too high at 3`).
    // Three is the smallest cap that still loads this component model.
    StoreLimitsBuilder::new()
        .memory_size(memory_bytes)
        .instances(3)
        .tables(16)
        .build()
}

fn empty_wasi() -> wasmtime_wasi::WasiCtx {
    let mut builder = wasmtime_wasi::WasiCtxBuilder::new();
    builder.allow_tcp(false);
    builder.allow_udp(false);
    builder.allow_ip_name_lookup(false);
    builder.build()
}

fn build_engine(cache_dir: &Path) -> anyhow::Result<Engine> {
    let mut cache_config = wasmtime::CacheConfig::new();
    cache_config.with_directory(cache_dir);
    let cache = wt(wasmtime::Cache::new(cache_config)).context("create wasmtime disk cache")?;
    let mut config = wasmtime::Config::new();
    enable_async(&mut config);
    config.wasm_component_model(true);
    config.epoch_interruption(true);
    config.cache(Some(cache));
    wt(Engine::new(&config)).context("create wasmtime engine")
}

#[allow(deprecated)]
fn enable_async(config: &mut wasmtime::Config) {
    // Wasmtime 52 deprecates this switch because async entry points are always available.
    // Spark still sets it so every store can yield on the epoch deadline.
    config.async_support(true);
}

fn host_state(state: &mut StoreState) -> &mut StoreState {
    state
}

fn build_linker(engine: &Engine) -> anyhow::Result<Linker<StoreState>> {
    let mut linker = Linker::new(engine);
    wt(wasmtime_wasi::p2::add_to_linker_async(&mut linker))?;
    wt(SparkPlugin::add_to_linker::<StoreState, HasSelf<StoreState>>(&mut linker, host_state))?;
    Ok(linker)
}

fn wt<T>(result: wasmtime::Result<T>) -> anyhow::Result<T> {
    result.map_err(|err| anyhow::anyhow!("{err:#}"))
}

fn build_http() -> anyhow::Result<reqwest::Client> {
    reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .no_proxy()
        .timeout(Duration::from_millis(4_000))
        .connect_timeout(Duration::from_millis(2_000))
        .build()
        .context("build plugin http client")
}

fn prepare_dir(path: PathBuf) -> anyhow::Result<PathBuf> {
    if path.as_os_str().is_empty() {
        anyhow::bail!("directory path is empty");
    }
    let expanded = expand_tilde(&path);
    let absolute = std::path::absolute(&expanded)
        .with_context(|| format!("resolve {}", expanded.display()))?;
    std::fs::create_dir_all(&absolute).with_context(|| format!("create {}", absolute.display()))?;
    Ok(absolute)
}

fn expand_tilde(path: &Path) -> PathBuf {
    let text = path.to_string_lossy();
    if text == "~" {
        return dirs::home_dir().unwrap_or_else(|| path.to_path_buf());
    }
    if let Some(rest) = text.strip_prefix("~/")
        && let Some(home) = dirs::home_dir()
    {
        return home.join(rest);
    }
    path.to_path_buf()
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().expect("wasm plugin host mutex poisoned")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn header_and_method_guards_block_smuggling_and_crlf() {
        assert!(usable_header("Accept", "application/json"));
        assert!(!usable_header("Host", "evil.example"));
        assert!(!usable_header("host", "evil.example"));
        assert!(!usable_header("Transfer-Encoding", "chunked"));
        assert!(!usable_header("Proxy-Authorization", "Basic abc"));
        assert!(!usable_header("X-Bad", "ok\r\nInjected: 1"));
        assert!(!usable_header("Bad:Name", "val"));
        assert!(!usable_header("", "val"));

        assert!(allowed_method(&reqwest::Method::GET));
        assert!(allowed_method(&reqwest::Method::POST));
        assert!(!allowed_method(&reqwest::Method::CONNECT));
        assert!(!allowed_method(&reqwest::Method::TRACE));
    }

    #[test]
    fn sanitize_id_blocks_path_traversal() {
        assert_eq!(sanitize_id("spark-ai"), "spark-ai");
        assert_eq!(sanitize_id("../etc/passwd"), ".._etc_passwd");
        assert_eq!(sanitize_id(".."), "plugin");
        assert_eq!(sanitize_id("."), "plugin");
        assert_eq!(sanitize_id(""), "plugin");
    }

    #[cfg(unix)]
    #[test]
    fn kv_file_is_owner_only() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("plug").join("kv.json");
        let snapshot = BTreeMap::from([("token".to_string(), "secret".to_string())]);
        write_kv_file(&path, &snapshot).unwrap();
        let mode = std::fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600, "mode was {mode:o}");
        let parent_mode = std::fs::metadata(path.parent().unwrap())
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(
            parent_mode & 0o777,
            0o700,
            "parent mode was {parent_mode:o}"
        );
        assert!(!path.with_file_name("kv.json.tmp").exists());
        assert_eq!(
            read_kv_file(&path).get("token").map(String::as_str),
            Some("secret")
        );
    }
}
