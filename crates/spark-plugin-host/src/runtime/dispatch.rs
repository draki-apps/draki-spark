use std::sync::Arc;
use std::time::Duration;

use spark_core::{PluginActionOutcome, QueryContext, SearchItem};
use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;

use crate::manifest::{MatchEnv, PluginManifest, PreparedQuery};

use super::epoch::CancelOnDrop;
use super::invoke::{run_execute_call, run_query_call};
use super::mapping::sort_scored;
use super::setup::{current_os, lock};
use super::{
    EXECUTE_TIMEOUT, HostInner, INTERACTIVE_EXECUTE_TIMEOUT, PluginEntry, QUERY_TIMEOUT,
    WasmPluginHost, entry_enabled,
};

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
        let matched = self.matching(&ctx);
        if matched.is_empty() {
            return Vec::new();
        }
        self.arm_epoch();
        let query_cancel = cancel.child_token();
        let _query_guard = CancelOnDrop(query_cancel.clone());
        let mut tasks = JoinSet::new();
        for entry in matched {
            let inner = Arc::clone(&self.inner);
            let task_cancel = query_cancel.clone();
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
                _ = query_cancel.cancelled() => {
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
                            if !err.is_cancelled() {
                                eprintln!("spark-plugin-host: plugin task failed: {err}");
                            }
                        }
                        None => break,
                    }
                }
            }
        }
        query_cancel.cancel();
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
        let Some(entry) = self.find_plugin(plugin_id) else {
            anyhow::bail!("unknown plugin `{plugin_id}`");
        };
        if !self.is_enabled(&entry.record.manifest.id) {
            anyhow::bail!("plugin `{}` is disabled", entry.record.manifest.id);
        }
        self.arm_epoch();
        let exec_cancel = cancel.child_token();
        let _exec_guard = CancelOnDrop(exec_cancel.clone());
        let inner = Arc::clone(&self.inner);
        let task_cancel = exec_cancel.clone();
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
            _ = exec_cancel.cancelled() => Err(anyhow::anyhow!("canceled")),
            _ = host_cancel.cancelled() => Err(anyhow::anyhow!("canceled")),
            joined = tasks.join_next() => match joined {
                Some(Ok(result)) => result,
                Some(Err(err)) if err.is_cancelled() => Err(anyhow::anyhow!("canceled")),
                Some(Err(err)) => Err(anyhow::anyhow!("plugin task failed: {err}")),
                None => Err(anyhow::anyhow!("plugin task did not run")),
            },
        };
        exec_cancel.cancel();
        tasks.abort_all();
        outcome
    }
}

async fn invoke_query(
    inner: Arc<HostInner>,
    entry: Arc<PluginEntry>,
    ctx: QueryContext,
    cancel: CancellationToken,
) -> Vec<(i32, SearchItem)> {
    let priority = entry.record.manifest.priority;
    let compiled = match inner.load_compiled_entry(&entry).await {
        Ok(compiled) => compiled,
        Err(err) => {
            eprintln!("spark-plugin-host: {}: {err:#}", entry.record.manifest.id);
            return Vec::new();
        }
    };
    let _permit = tokio::select! {
        biased;
        _ = cancel.cancelled() => return Vec::new(),
        _ = inner.scope_token.cancelled() => return Vec::new(),
        permit = inner.wasm_permits.acquire() => match permit {
            Ok(permit) => permit,
            Err(_) => return Vec::new(),
        },
    };
    let call_cancel = cancel.child_token();
    let _call_guard = CancelOnDrop(call_cancel.clone());
    let run = run_query_call(&inner, &entry, &compiled, &ctx, &call_cancel);
    let items = match tokio::time::timeout(QUERY_TIMEOUT, run).await {
        Ok(Ok(items)) => items,
        Ok(Err(err)) => {
            if !call_cancel.is_cancelled() && !inner.scope_token.is_cancelled() {
                eprintln!(
                    "spark-plugin-host: {} query failed: {err:#}",
                    entry.record.manifest.id
                );
            }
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
    let compiled = inner.load_compiled_entry(&entry).await?;
    let _permit = tokio::select! {
        biased;
        _ = cancel.cancelled() => anyhow::bail!("canceled"),
        _ = inner.scope_token.cancelled() => anyhow::bail!("canceled"),
        permit = inner.wasm_permits.acquire() => {
            permit.map_err(|_| anyhow::anyhow!("plugin host is shutting down"))?
        }
    };
    let call_cancel = cancel.child_token();
    let _call_guard = CancelOnDrop(call_cancel.clone());
    let run = run_execute_call(
        &inner,
        &entry,
        &compiled,
        &action_id,
        &payload,
        &call_cancel,
    );
    match tokio::time::timeout(entry.execute_timeout, run).await {
        Ok(result) => result,
        Err(_) => anyhow::bail!("{} execute timed out", entry.record.manifest.id),
    }
}

pub(super) fn execute_timeout_for(manifest: &PluginManifest) -> Duration {
    let interactive = manifest.permissions.capabilities.iter().any(|cap| {
        matches!(
            cap.trim().to_ascii_lowercase().as_str(),
            "media:capture" | "media:eyedropper"
        )
    });
    if interactive {
        INTERACTIVE_EXECUTE_TIMEOUT
    } else {
        EXECUTE_TIMEOUT
    }
}

impl HostInner {
    pub(super) fn matching(&self, ctx: &QueryContext) -> Vec<Arc<PluginEntry>> {
        if let Some(raw_trigger) = ctx.trigger.as_deref() {
            let trimmed = raw_trigger.trim();
            if trimmed.is_empty() {
                return Vec::new();
            }
            let os = current_os();
            let plugins = lock(&self.plugins);
            let overrides = lock(&self.user_overrides);
            return plugins
                .iter()
                .filter(|entry| {
                    entry_enabled(entry, &overrides, os) && entry.matches_explicit_trigger(trimmed)
                })
                .cloned()
                .collect();
        }
        if ctx.terms.trim().is_empty() {
            return Vec::new();
        }
        let has_browser = lock(&self.active_browser_tab).is_some();
        let (active_dir, selected_files, has_window) = {
            let active = lock(&self.active_context);
            let window = active.source_pid.is_some()
                || !active.source_app.trim().is_empty()
                || !active.source_bundle_id.trim().is_empty();
            (
                active.active_dir.clone(),
                active.selected_files.clone(),
                window,
            )
        };
        let prepared = PreparedQuery::new(&ctx.terms, &selected_files);
        if prepared.is_empty() {
            return Vec::new();
        }
        let env = MatchEnv {
            active_dir: active_dir.as_deref(),
            selected_files: &selected_files,
            browser: has_browser,
            window: has_window,
        };
        let os = current_os();
        let plugins = lock(&self.plugins);
        let overrides = lock(&self.user_overrides);
        plugins
            .iter()
            .filter(|entry| entry.record.manifest.global && entry_enabled(entry, &overrides, os))
            .filter(|entry| match &entry.compiled_global_match {
                Some(compiled) => compiled.matches_prepared(&prepared, &env),
                None => true,
            })
            .cloned()
            .collect()
    }
}

#[cfg(test)]
#[path = "dispatch_tests.rs"]
mod tests;
