use std::sync::Arc;

use spark_core::{PluginActionOutcome, QueryContext, SearchItem};
use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;
use wasmtime::Engine;

use crate::manifest::{MatchEnv, PluginManifest};

use super::invoke::{run_execute_call, run_query_call};
use super::mapping::sort_scored;
use super::setup::{current_os, lock, trigger_matches};
use super::{
    EPOCH_INTERVAL, EXECUTE_TIMEOUT, HostInner, INTERACTIVE_EXECUTE_TIMEOUT, PluginEntry,
    QUERY_TIMEOUT, WasmPluginHost, entry_enabled,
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
    let timeout = execute_timeout_for(&entry.record.manifest);
    let run = run_execute_call(&inner, &entry, &compiled, &action_id, &payload, &cancel);
    match tokio::time::timeout(timeout, run).await {
        Ok(result) => result,
        Err(_) => anyhow::bail!("{} execute timed out", entry.record.manifest.id),
    }
}

pub(super) fn execute_timeout_for(manifest: &PluginManifest) -> std::time::Duration {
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

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::time::Duration;

    use crate::manifest::discover_plugins;

    use super::*;

    fn manifest_with_caps(caps: &[&str]) -> PluginManifest {
        let quoted = caps
            .iter()
            .map(|cap| format!("\"{cap}\""))
            .collect::<Vec<_>>()
            .join(", ");
        let raw = format!(
            "id = \"demo\"\nname = \"Demo\"\nversion = \"0.1.0\"\ndescription = \"d\"\n\
             entry = \"demo.wasm\"\ntrigger = \"dm\"\nicon_key = \"plugin\"\n\
             accent_hex = \"#111111\"\nplaceholder = \"d\"\n\n\
             [permissions]\ncapabilities = [{quoted}]\n"
        );
        toml::from_str(&raw).expect("parse manifest")
    }

    #[test]
    fn timeout_selection_splits_query_execute_and_interactive_capabilities() {
        assert_eq!(QUERY_TIMEOUT, Duration::from_secs(4));
        assert_eq!(EXECUTE_TIMEOUT, Duration::from_secs(30));
        assert_eq!(INTERACTIVE_EXECUTE_TIMEOUT, Duration::from_secs(120));

        assert_eq!(
            execute_timeout_for(&manifest_with_caps(&[])),
            EXECUTE_TIMEOUT
        );
        assert_eq!(
            execute_timeout_for(&manifest_with_caps(&["exec", "fs:write", "media:pdf"])),
            EXECUTE_TIMEOUT
        );
        assert_eq!(
            execute_timeout_for(&manifest_with_caps(&[" MEDIA:CAPTURE "])),
            INTERACTIVE_EXECUTE_TIMEOUT
        );
        assert_eq!(
            execute_timeout_for(&manifest_with_caps(&["Media:Eyedropper"])),
            INTERACTIVE_EXECUTE_TIMEOUT
        );

        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../plugins");
        let records = discover_plugins(&[root]);
        let timeout_of = |id: &str| {
            let record = records
                .iter()
                .find(|item| item.manifest.id == id)
                .unwrap_or_else(|| panic!("missing bundled plugin {id}"));
            execute_timeout_for(&record.manifest)
        };
        assert_eq!(timeout_of("ocr-qr"), INTERACTIVE_EXECUTE_TIMEOUT);
        assert_eq!(timeout_of("color-picker"), INTERACTIVE_EXECUTE_TIMEOUT);
        for non_interactive in [
            "pdf-tools",
            "archive-compress",
            "docker-manager",
            "k8s-manager",
            "totp-vault",
        ] {
            assert_eq!(
                timeout_of(non_interactive),
                EXECUTE_TIMEOUT,
                "{non_interactive}"
            );
        }
    }

    #[test]
    fn bundled_manifests_enforce_tmux_os_gate_fs_read_and_valid_context_actions() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../plugins");
        let records = discover_plugins(&[root]);
        let find = |id: &str| {
            &records
                .iter()
                .find(|record| record.manifest.id == id)
                .unwrap_or_else(|| panic!("missing {id}"))
                .manifest
        };

        let tmux = find("tmux");
        assert!(tmux.is_enabled_by_default_on("macos"));
        assert!(tmux.is_enabled_by_default_on("linux"));
        assert!(!tmux.is_enabled_by_default_on("windows"));

        assert!(
            find("qr-code")
                .effective_capabilities()
                .iter()
                .any(|cap| cap == "fs:read")
        );
        assert!(
            find("process-manager")
                .effective_capabilities()
                .iter()
                .any(|cap| cap == "fs:read")
        );
        assert_eq!(
            find("image-tools")
                .global_match
                .as_ref()
                .unwrap()
                .extensions,
            vec!["png", "jpg", "jpeg", "webp"]
        );

        for record in &records {
            let id = record.manifest.id.as_str();
            for action in &record.manifest.provides.context_actions {
                assert!(
                    !action.targets.is_empty(),
                    "{id}: context action `{}` has empty targets",
                    action.id
                );
                if action.action_id.as_deref().unwrap_or("").is_empty() {
                    assert_eq!(
                        (id, action.id.as_str()),
                        ("live-grep", "search-here"),
                        "unexpected empty action_id on {id}:{}",
                        action.id
                    );
                }
            }
        }
        for cleared in [
            "docker-manager",
            "k8s-manager",
            "process-manager",
            "jwt-cert",
        ] {
            assert!(
                find(cleared).provides.context_actions.is_empty(),
                "{cleared} still declares stale context_actions"
            );
        }
    }
}
