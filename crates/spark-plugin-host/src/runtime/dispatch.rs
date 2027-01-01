use std::sync::Arc;

use spark_core::{PluginActionOutcome, QueryContext, SearchItem};
use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;
use wasmtime::Engine;

use crate::manifest::{MatchEnv, PluginManifest};

use super::invoke::{run_execute_call, run_query_call};
use super::mapping::sort_scored;
use super::setup::{current_os, lock, trigger_matches};
use super::{EPOCH_INTERVAL, HostInner, PluginEntry, QUERY_TIMEOUT, WasmPluginHost, entry_enabled};

impl WasmPluginHost {
    /// Manifest-only OS permission requirements for `trigger`. Never wakes Wasm.
    pub fn required_os_permissions(&self, trigger: &str) -> Option<(String, String, Vec<String>)> {
        self.required_os_permissions_for_trigger(trigger)
    }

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
        let mut scored = Vec::new();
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
                        Some(Ok(batch)) => scored.extend(batch),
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
        sort_scored(&mut scored);
        let mut items: Vec<_> = scored.into_iter().map(|(_, item)| item).collect();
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
    entry: Arc<PluginEntry>,
    ctx: QueryContext,
    cancel: CancellationToken,
) -> Vec<(i32, SearchItem)> {
    let priority = entry.record.manifest.priority;
    let compiled = match inner.load_compiled(&entry.record.wasm_path).await {
        Ok(compiled) => compiled,
        Err(err) => {
            eprintln!("spark-plugin-host: {}: {err:#}", entry.record.manifest.id);
            return Vec::new();
        }
    };
    if cancel.is_cancelled() || inner.scope_token.is_cancelled() {
        return Vec::new();
    }
    let run = run_query_call(&inner, &entry, &compiled, &ctx, &cancel);
    let items = match tokio::time::timeout(QUERY_TIMEOUT, run).await {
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
    };
    items.into_iter().map(|item| (priority, item)).collect()
}

async fn invoke_execute(
    inner: Arc<HostInner>,
    entry: Arc<PluginEntry>,
    action_id: String,
    payload: String,
    cancel: CancellationToken,
) -> anyhow::Result<PluginActionOutcome> {
    let compiled = inner.load_compiled(&entry.record.wasm_path).await?;
    if cancel.is_cancelled() || inner.scope_token.is_cancelled() {
        anyhow::bail!("canceled");
    }
    let run = run_execute_call(&inner, &entry, &compiled, &action_id, &payload, &cancel);
    match tokio::time::timeout(QUERY_TIMEOUT, run).await {
        Ok(result) => result,
        Err(_) => anyhow::bail!("{} execute timed out", entry.record.manifest.id),
    }
}

impl HostInner {
    pub(super) fn matching(&self, ctx: &QueryContext) -> Vec<Arc<PluginEntry>> {
        let os = current_os();
        let has_browser = lock(&self.active_browser_tab).is_some();
        let active = lock(&self.active_context);
        let env = MatchEnv {
            active_dir: active.active_dir.as_deref(),
            selected_files: &active.selected_files,
            browser: has_browser,
            window: active.source_pid.is_some()
                || !active.source_app.trim().is_empty()
                || !active.source_bundle_id.trim().is_empty(),
        };
        let plugins = lock(&self.plugins);
        let overrides = lock(&self.user_overrides);
        plugins
            .iter()
            .filter(|entry| entry_enabled(entry, &overrides, os))
            .filter(|entry| trigger_matches(&entry.record.manifest, ctx.trigger.as_deref()))
            .filter(|entry| global_prefilter(&entry.record.manifest, ctx, &env))
            .cloned()
            .collect()
    }
}

fn global_prefilter(manifest: &PluginManifest, ctx: &QueryContext, env: &MatchEnv<'_>) -> bool {
    if ctx.trigger.is_some() || !manifest.global {
        return ctx.trigger.is_some();
    }
    if ctx.terms.trim().is_empty() {
        return false;
    }
    match &manifest.global_match {
        Some(matcher) => matcher.matches(&ctx.terms, env),
        None => true,
    }
}
