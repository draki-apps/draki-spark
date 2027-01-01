use std::sync::Arc;

use spark_core::{
    ItemAction as CoreAction, ItemKind, NamedAction, PluginActionOutcome, QueryContext, SearchItem,
};
use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;
use wasmtime::component::Component;
use wasmtime::component::ResourceTable;
use wasmtime::{Engine, Store};

use super::setup::{empty_wasi, store_limits, wt};
use super::{
    EPOCH_INTERVAL, HostInner, PluginEntry, QUERY_TIMEOUT, SparkPlugin, StoreState, WasmPluginHost,
    draki,
};

impl WasmPluginHost {
    pub(super) async fn query_plugins(
        &self,
        ctx: QueryContext,
        cancel: CancellationToken,
    ) -> Vec<SearchItem> {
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

    pub(super) async fn execute_action(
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

pub(super) async fn epoch_pump(engine: Engine) {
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

pub(super) fn open_store(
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

pub(super) fn query_input(ctx: &QueryContext) -> draki::spark_plugin::types::QueryInput {
    draki::spark_plugin::types::QueryInput {
        raw_query: ctx.raw_query.clone(),
        trigger: ctx.trigger.clone(),
        terms: ctx.terms.clone(),
        limit: u32::try_from(ctx.limit).unwrap_or(u32::MAX),
    }
}

pub(super) fn map_result(
    plugin_id: &str,
    item: draki::spark_plugin::types::ResultItem,
) -> SearchItem {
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

pub(super) fn action_icon_key(kind: draki::spark_plugin::types::ActionKind) -> Option<String> {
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

pub(super) fn map_action(
    plugin_id: &str,
    action: &draki::spark_plugin::types::ItemAction,
) -> CoreAction {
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

pub(super) fn map_outcome(
    outcome: draki::spark_plugin::types::ActionOutcome,
) -> PluginActionOutcome {
    PluginActionOutcome {
        close_launcher: outcome.close_launcher,
        toast: outcome.toast,
        copy_text: outcome.copy_text,
        open_url: outcome.open_url,
        replace_query: outcome.replace_query,

        refresh_results: false,
    }
}
