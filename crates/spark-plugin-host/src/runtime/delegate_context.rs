//! Frontmost-app context providers contributed by plugins (`[provides.context_provider]`).
//!
//! Matching is manifest-only, so apps no plugin claims never wake Wasm. Claiming plugins run in
//! descending priority inside one shared budget; `Ok(None)`, errors, timeouts, and contexts that
//! fail host-side path validation all fall through to the next plugin. The caller falls back to
//! the built-in `ContextProviderRegistry` when every plugin abstains.

use std::cmp::Reverse;
use std::future::Future;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use spark_core::{ActiveContext, FrontmostAppRef};
use tokio_util::sync::CancellationToken;

use super::draki::spark_plugin::types::{FrontmostApp, ProvidedContext};
use super::epoch::CancelOnDrop;
use super::setup::{current_os, lock, wt};
use super::store::open_store;
use super::{HostInner, PluginEntry, WasmPluginHost, entry_enabled};

const MAX_SELECTED_FILES: usize = 256;

impl WasmPluginHost {
    /// Ids of enabled plugins whose manifest claims `app` on this OS, highest priority first.
    /// Never wakes Wasm.
    pub fn context_provider_ids(&self, app: &FrontmostAppRef) -> Vec<String> {
        self.inner
            .context_candidates(app)
            .into_iter()
            .map(|entry| entry.record.manifest.id.clone())
            .collect()
    }

    /// True when at least one enabled plugin statically claims `app`. Never wakes Wasm.
    pub fn claims_context(&self, app: &FrontmostAppRef) -> bool {
        !self.inner.context_candidates(app).is_empty()
    }

    /// First valid, non-empty context from the claiming plugins, all bounded by `budget`.
    pub async fn resolve_context(
        &self,
        app: &FrontmostAppRef,
        budget: Duration,
        cancel: CancellationToken,
    ) -> Option<ActiveContext> {
        let candidates = self.inner.context_candidates(app);
        if candidates.is_empty() || cancel.is_cancelled() || self.scope.is_cancelled() {
            return None;
        }
        self.arm_epoch();
        let deadline = Instant::now() + budget;
        let wit_app = to_wit_app(app);
        let inner = Arc::clone(&self.inner);
        first_valid_context(candidates, app, |entry| {
            let inner = Arc::clone(&inner);
            let wit_app = wit_app.clone();
            let call_cancel = cancel.child_token();
            async move {
                let _guard = CancelOnDrop(call_cancel.clone());
                let remaining = deadline.saturating_duration_since(Instant::now());
                if remaining.is_zero() {
                    anyhow::bail!("context budget exhausted");
                }
                let call = inner.invoke_context(&entry, &wit_app, &call_cancel);
                match tokio::time::timeout(remaining, call).await {
                    Ok(result) => result,
                    Err(_) => Err(anyhow::anyhow!("context provider timed out")),
                }
            }
        })
        .await
    }

    /// Compiles every enabled context-provider plugin in the background so the first summon only
    /// pays for instantiation.
    pub fn warm_context_providers(&self) {
        if tokio::runtime::Handle::try_current().is_err() {
            return;
        }
        self.arm_epoch();
        for entry in self.inner.enabled_context_entries() {
            let inner = Arc::clone(&self.inner);
            let shutdown = self.scope.token();
            self.scope.spawn(async move {
                tokio::select! {
                    biased;
                    _ = shutdown.cancelled() => {}
                    loaded = inner.load_compiled_entry(&entry) => {
                        if let Err(err) = loaded {
                            eprintln!("spark-plugin-host: warm context provider failed: {err:#}");
                        }
                    }
                }
            });
        }
    }
}

impl HostInner {
    fn enabled_context_entries(&self) -> Vec<Arc<PluginEntry>> {
        let os = current_os();
        let plugins = lock(&self.plugins);
        let overrides = lock(&self.user_overrides);
        plugins
            .iter()
            .filter(|entry| {
                entry
                    .record
                    .manifest
                    .provides
                    .context_provider
                    .as_ref()
                    .is_some_and(|provider| provider.supports_os(os))
                    && entry_enabled(entry, &overrides, os)
            })
            .cloned()
            .collect()
    }

    pub(super) fn context_candidates(&self, app: &FrontmostAppRef) -> Vec<Arc<PluginEntry>> {
        let os = current_os();
        let mut matched: Vec<(i32, Arc<PluginEntry>)> = self
            .enabled_context_entries()
            .into_iter()
            .filter_map(|entry| {
                let provider = entry.record.manifest.provides.context_provider.as_ref()?;
                provider
                    .matches(os, app.bundle_id.as_deref(), app.name.as_deref())
                    .then_some((provider.priority, entry))
            })
            .collect();
        matched.sort_by(|(left_priority, left), (right_priority, right)| {
            (Reverse(*left_priority), &left.record.manifest.id)
                .cmp(&(Reverse(*right_priority), &right.record.manifest.id))
        });
        matched.into_iter().map(|(_, entry)| entry).collect()
    }

    async fn invoke_context(
        self: &Arc<Self>,
        entry: &PluginEntry,
        app: &FrontmostApp,
        cancel: &CancellationToken,
    ) -> anyhow::Result<Option<ProvidedContext>> {
        let compiled = self.load_compiled_entry(entry).await?;
        let mut store = open_store(self, entry, cancel);
        let instance = wt(compiled.pre.instantiate_async(&mut store).await)?;
        let (output,) = wt(instance
            .func_resolve_context()
            .call_async(&mut store, (app,))
            .await)?;
        output.map_err(anyhow::Error::msg)
    }
}

/// Runs `invoke` over `candidates` in order and returns the first context that survives
/// [`validate_provided`]. `Ok(None)` and errors both fall through.
pub(super) async fn first_valid_context<F, Fut>(
    candidates: Vec<Arc<PluginEntry>>,
    app: &FrontmostAppRef,
    mut invoke: F,
) -> Option<ActiveContext>
where
    F: FnMut(Arc<PluginEntry>) -> Fut,
    Fut: Future<Output = anyhow::Result<Option<ProvidedContext>>>,
{
    for entry in candidates {
        let id = entry.record.manifest.id.clone();
        match invoke(entry).await {
            Ok(Some(provided)) => {
                if let Some(ctx) = validate_provided(&id, app, provided) {
                    return Some(ctx);
                }
            }
            Ok(None) => {}
            Err(err) => eprintln!("spark-plugin-host: context provider `{id}` failed: {err:#}"),
        }
    }
    None
}

/// Keeps only absolute, existing paths (directory for `active_dir`) and stamps the source app.
/// Returns `None` when nothing valid remains so the caller can fall through.
pub(super) fn validate_provided(
    plugin_id: &str,
    app: &FrontmostAppRef,
    provided: ProvidedContext,
) -> Option<ActiveContext> {
    let active_dir = provided
        .active_dir
        .as_deref()
        .and_then(normalize_absolute)
        .filter(|path| path.is_dir());
    let mut selected_files: Vec<PathBuf> = Vec::new();
    for raw in &provided.selected_files {
        if selected_files.len() >= MAX_SELECTED_FILES {
            break;
        }
        if let Some(path) = normalize_absolute(raw).filter(|path| path.exists())
            && !selected_files.contains(&path)
        {
            selected_files.push(path);
        }
    }
    if active_dir.is_none() && selected_files.is_empty() {
        return None;
    }
    Some(ActiveContext {
        provider_id: plugin_id.to_string(),
        source_app: app.name.clone().unwrap_or_default(),
        source_bundle_id: app.bundle_id.clone().unwrap_or_default(),
        source_pid: app.pid,
        active_dir,
        selected_files,
    })
}

/// Absolute path without `..`, `.`, duplicate separators, or a trailing slash.
pub(super) fn normalize_absolute(raw: &str) -> Option<PathBuf> {
    let trimmed = raw.trim_end_matches(['\n', '\r']);
    if trimmed.is_empty() || trimmed.contains('\0') {
        return None;
    }
    let path = Path::new(trimmed);
    if !path.is_absolute()
        || path
            .components()
            .any(|component| matches!(component, Component::ParentDir))
    {
        return None;
    }
    Some(path.components().collect())
}

fn to_wit_app(app: &FrontmostAppRef) -> FrontmostApp {
    FrontmostApp {
        pid: app
            .pid
            .filter(|pid| *pid > 0)
            .and_then(|pid| u32::try_from(pid).ok()),
        bundle_id: app.bundle_id.clone(),
        name: app.name.clone(),
    }
}

#[cfg(test)]
#[path = "delegate_context_tests.rs"]
mod tests;
