#![allow(unused_imports)]
use std::collections::{BTreeMap, HashSet};
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard};

use anyhow::{Context, bail};
use serde::Serialize;
use serde_json::Value;
use spark_core::{
    AsyncClose, AsyncPluginProvider, ClipboardStore, HotkeySetupManager, PluginActionOutcome,
    PluginHotkeyStore, PluginTriggerMeta, QueryContext, QueryResponse, SearchItem, SparkEngine,
    SummonContext,
};
use spark_plugin_host::{PluginManifest, WasmPluginHost};
use spark_plugins_builtin::BuiltinPluginRegistry;
use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;

use super::commands::*;
use super::model::*;
use super::parse::*;

impl Session {
    pub(crate) fn open(paths: &Paths) -> anyhow::Result<Self> {
        let wasm = Arc::new(WasmPluginHost::new(
            vec![paths.plugins_dir.clone()],
            paths.data_dir.join("wasm-cache"),
            paths.data_dir.clone(),
        )?);
        let runtime = Arc::new(PluginRuntime::new(
            paths.config_dir.clone(),
            Arc::clone(&wasm),
        ));
        Ok(Self { runtime, wasm })
    }

    pub(crate) async fn close(&self) {
        self.wasm.close().await;
    }
}
impl PluginRuntime {
    pub(crate) fn new(config_dir: PathBuf, wasm: Arc<WasmPluginHost>) -> Self {
        let builtins = Arc::new(BuiltinPluginRegistry::new(config_dir.clone()));
        let persisted = read_state_map(&config_dir.join(STATE_FILE));
        let mut core_and_wasm = BTreeMap::new();
        for capability in CORE_CAPABILITIES {
            let enabled = persisted.get(capability.id).copied().unwrap_or(true);
            core_and_wasm.insert(capability.id.to_string(), enabled);
        }
        for manifest in wasm.loaded_manifests() {
            let enabled = persisted.get(&manifest.id).copied().unwrap_or(true);
            core_and_wasm.insert(manifest.id.clone(), enabled);
            wasm.set_enabled(&manifest.id, enabled);
        }
        Self {
            config_dir,
            builtins,
            wasm,
            core_and_wasm: Mutex::new(core_and_wasm),
        }
    }

    pub(crate) fn apply_core(&self, engine: &SparkEngine) {
        let state = lock(&self.core_and_wasm);
        for capability in CORE_CAPABILITIES {
            let enabled = state.get(capability.id).copied().unwrap_or(true);
            engine.set_core_plugin_enabled(capability.id, enabled);
        }
    }

    pub(crate) fn set_enabled(&self, id: &str, enabled: bool) -> anyhow::Result<()> {
        if CORE_CAPABILITIES
            .iter()
            .any(|capability| capability.id == id)
        {
            lock(&self.core_and_wasm).insert(id.to_string(), enabled);
            return persist_state_entry(&self.config_dir.join(STATE_FILE), id, enabled);
        }
        if self.owns_builtin(id) {
            return self.builtins.set_enabled(id, enabled);
        }
        if self
            .wasm
            .loaded_manifests()
            .iter()
            .any(|manifest| manifest.id.eq_ignore_ascii_case(id))
        {
            lock(&self.core_and_wasm).insert(id.to_string(), enabled);
            persist_state_entry(&self.config_dir.join(STATE_FILE), id, enabled)?;
            self.wasm.set_enabled(id, enabled);
            return Ok(());
        }
        bail!("unknown plugin `{id}`");
    }

    pub(crate) fn list(&self) -> Vec<PluginInfo> {
        let state = lock(&self.core_and_wasm).clone();
        let mut plugins = Vec::new();
        for capability in CORE_CAPABILITIES {
            plugins.push(PluginInfo {
                id: capability.id.to_string(),
                name: capability.name.to_string(),
                description: capability.description.to_string(),
                trigger: capability.trigger.to_string(),
                triggers: capability
                    .triggers
                    .iter()
                    .map(|trigger| (*trigger).to_string())
                    .collect(),
                category: "core".to_string(),
                enabled: state.get(capability.id).copied().unwrap_or(true),
            });
        }
        for manifest in self.wasm.loaded_manifests() {
            let enabled = state
                .get(&manifest.id)
                .copied()
                .unwrap_or_else(|| self.wasm.is_enabled(&manifest.id));
            plugins.push(wasm_info(&manifest, enabled));
        }
        for builtin in self.builtins.list_plugins() {
            plugins.push(PluginInfo {
                id: builtin.id.clone(),
                name: builtin.name,
                description: builtin.description,
                trigger: builtin.trigger.clone(),
                triggers: vec![builtin.trigger],
                category: builtin.category,
                enabled: builtin.enabled,
            });
        }
        plugins
    }

    pub(crate) fn owns_builtin(&self, plugin_id: &str) -> bool {
        self.builtins
            .list_plugins()
            .iter()
            .any(|plugin| plugin.id.eq_ignore_ascii_case(plugin_id))
    }
}
impl AsyncPluginProvider for PluginRuntime {
    fn static_triggers(&self) -> Vec<PluginTriggerMeta> {
        let mut triggers = Vec::new();
        let mut seen = HashSet::new();
        for meta in self.wasm.static_triggers() {
            if seen.insert(meta.trigger.to_ascii_lowercase()) {
                triggers.push(meta);
            }
        }
        for meta in self.builtins.static_triggers() {
            if seen.insert(meta.trigger.to_ascii_lowercase()) {
                triggers.push(meta);
            }
        }
        triggers
    }

    fn query<'a>(
        &'a self,
        ctx: QueryContext,
        cancel: CancellationToken,
    ) -> Pin<Box<dyn Future<Output = Vec<SearchItem>> + Send + 'a>> {
        let builtins = Arc::clone(&self.builtins);
        let wasm = Arc::clone(&self.wasm);
        Box::pin(async move {
            if cancel.is_cancelled() {
                return Vec::new();
            }
            let mut tasks = JoinSet::new();
            let builtin_ctx = ctx.clone();
            let builtin_cancel = cancel.clone();
            tasks.spawn(async move {
                tokio::select! {
                    biased;
                    _ = builtin_cancel.cancelled() => Vec::new(),
                    items = builtins.query(builtin_ctx, builtin_cancel.clone()) => items,
                }
            });
            let wasm_ctx = ctx;
            let wasm_cancel = cancel.clone();
            tasks.spawn(async move {
                tokio::select! {
                    biased;
                    _ = wasm_cancel.cancelled() => Vec::new(),
                    items = wasm.query(wasm_ctx, wasm_cancel.clone()) => items,
                }
            });
            let mut items = Vec::new();
            loop {
                tokio::select! {
                    biased;
                    _ = cancel.cancelled() => {
                        tasks.abort_all();
                        return Vec::new();
                    }
                    joined = tasks.join_next() => {
                        match joined {
                            Some(Ok(batch)) => items.extend(batch),
                            Some(Err(_)) => {}
                            None => break,
                        }
                    }
                }
            }
            items
        })
    }

    fn execute<'a>(
        &'a self,
        plugin_id: &'a str,
        action_id: &'a str,
        payload: &'a str,
        cancel: CancellationToken,
    ) -> Pin<Box<dyn Future<Output = anyhow::Result<PluginActionOutcome>> + Send + 'a>> {
        let builtins = Arc::clone(&self.builtins);
        let wasm = Arc::clone(&self.wasm);
        let plugin_id = plugin_id.to_owned();
        let action_id = action_id.to_owned();
        let payload = payload.to_owned();
        let builtin = self.owns_builtin(&plugin_id);
        Box::pin(async move {
            if cancel.is_cancelled() {
                bail!("cancelled");
            }
            if builtin {
                return builtins
                    .execute(&plugin_id, &action_id, &payload, cancel)
                    .await;
            }
            wasm.execute(&plugin_id, &action_id, &payload, cancel).await
        })
    }
}
pub(crate) fn wasm_info(manifest: &PluginManifest, enabled: bool) -> PluginInfo {
    let triggers = manifest
        .to_trigger_metas()
        .into_iter()
        .map(|meta| meta.trigger)
        .collect();
    PluginInfo {
        id: manifest.id.clone(),
        name: manifest.name.clone(),
        description: manifest.description.clone(),
        trigger: manifest.trigger.clone(),
        triggers,
        category: "wasm".to_string(),
        enabled,
    }
}
