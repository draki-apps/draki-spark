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

use super::model::*;
use super::parse::*;
use super::runtime::*;

pub(crate) async fn search_command(
    session: &Session,
    paths: &Paths,
    query: &str,
    limit: usize,
    focused: bool,
    frontmost_app: Option<String>,
) -> anyhow::Result<String> {
    let engine = open_engine(session, paths)?;
    replay_activations(&engine, &paths.data_dir.join(ACTIVATIONS_FILE));
    let summon = SummonContext {
        focused_in_text_input: focused,
        frontmost_app,
        ..SummonContext::default()
    };
    let response: QueryResponse = engine.search_with_context(query, limit, &summon).await;
    serde_json::to_string(&response).context("encode search response")
}
pub(crate) async fn execute_command(
    session: &Session,
    paths: &Paths,
    plugin: &str,
    action: &str,
    payload: &str,
) -> anyhow::Result<String> {
    let engine = open_engine(session, paths)?;
    let outcome = engine
        .execute_plugin_action(plugin, action, payload)
        .await?;
    serde_json::to_string(&outcome).context("encode plugin action")
}
pub(crate) fn open_engine(session: &Session, paths: &Paths) -> anyhow::Result<SparkEngine> {
    let clipboard = Arc::new(open_clipboard(paths)?);
    let provider = Arc::clone(&session.runtime) as Arc<dyn AsyncPluginProvider>;
    let engine = SparkEngine::new(clipboard, provider);
    session.runtime.apply_core(&engine);
    Ok(engine)
}
pub(crate) fn open_clipboard(paths: &Paths) -> anyhow::Result<ClipboardStore> {
    ClipboardStore::open(&paths.data_dir.join("clipboard.sqlite"))
}
pub(crate) fn pin_clip(paths: &Paths, id: i64, pinned: bool) -> anyhow::Result<String> {
    let store = open_clipboard(paths)?;
    let needle = format!("clipboard:{id}");
    let items = store.search("", 1_000)?;
    let Some(item) = items.iter().find(|item| item.id == needle) else {
        bail!("clipboard entry {id} was not found");
    };
    let currently = item.badge.as_deref() == Some("Pinned");
    let now = if currently == pinned {
        currently
    } else {
        store.toggle_pin(id)?
    };
    Ok(serde_json::json!({ "id": id, "pinned": now }).to_string())
}
pub(crate) fn hotkey_status(config_dir: &Path) -> anyhow::Result<String> {
    let manager = HotkeySetupManager::load_or_default(config_dir);
    let status = manager.inspect_status();
    let store = PluginHotkeyStore::load_or_default(config_dir);
    serde_json::to_string(&serde_json::json!({
        "active_hotkey": status.active_hotkey,
        "needs_onboarding": status.needs_onboarding,
        "strategy": status.strategy,
        "macos_spotlight_enabled": status.macos_spotlight_enabled,
        "input_source_conflict": status.input_source_conflict,
        "spotlight_disabled_by_spark": status.spotlight_disabled_by_spark,
        "guidance": status.guidance,
        "plugin_hotkeys": store.bindings(),
    }))
    .context("encode hotkey status")
}
pub(crate) fn record_activation(
    paths: &Paths,
    query: &str,
    item_id: &str,
) -> anyhow::Result<String> {
    let path = paths.data_dir.join(ACTIVATIONS_FILE);
    let mut log = load_activations(&path);
    log.events.push(ActivationEvent {
        query: query.to_string(),
        item_id: item_id.to_string(),
    });
    save_activations(&path, &log)?;
    let usage_count = log
        .events
        .iter()
        .filter(|event| event.item_id == item_id)
        .count();
    Ok(serde_json::json!({
        "query": query,
        "item_id": item_id,
        "usage_count": usage_count,
    })
    .to_string())
}
pub(crate) fn replay_activations(engine: &SparkEngine, path: &Path) {
    for event in &load_activations(path).events {
        engine.record_activation(&event.query, &event.item_id);
    }
}
pub(crate) fn load_activations(path: &Path) -> ActivationLog {
    let Ok(bytes) = std::fs::read(path) else {
        return ActivationLog::default();
    };
    serde_json::from_slice(&bytes).unwrap_or_default()
}
pub(crate) fn save_activations(path: &Path, log: &ActivationLog) -> anyhow::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let body = serde_json::to_vec_pretty(log).context("encode activations")?;
    std::fs::write(path, body).with_context(|| format!("write {}", path.display()))
}
pub(crate) fn inspect_spotlight(config_dir: &Path, plist_json: &str) -> anyhow::Result<String> {
    let manager = HotkeySetupManager::load_or_default(config_dir);
    let status = manager.inspect_document(plist_json)?;
    serde_json::to_string(&status).context("encode spotlight inspection")
}
pub(crate) fn read_state_map(path: &Path) -> BTreeMap<String, bool> {
    let Ok(bytes) = std::fs::read(path) else {
        return BTreeMap::new();
    };
    let Ok(value) = serde_json::from_slice::<Value>(&bytes) else {
        return BTreeMap::new();
    };
    let Some(map) = value.as_object() else {
        return BTreeMap::new();
    };
    map.iter()
        .filter_map(|(key, val)| val.as_bool().map(|flag| (key.clone(), flag)))
        .collect()
}
pub(crate) fn persist_state_entry(path: &Path, id: &str, enabled: bool) -> anyhow::Result<()> {
    let mut merged: BTreeMap<String, Value> = std::fs::read(path)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default();
    merged.insert(id.to_string(), Value::Bool(enabled));
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let bytes = serde_json::to_vec_pretty(&merged).context("encode plugin toggles")?;
    let file_name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| STATE_FILE.to_string());
    let temporary = path.with_file_name(format!("{file_name}.tmp"));
    std::fs::write(&temporary, bytes).with_context(|| format!("write {}", temporary.display()))?;
    if let Err(err) = std::fs::rename(&temporary, path) {
        let _removed = std::fs::remove_file(&temporary);
        return Err(err).with_context(|| format!("rename {}", path.display()));
    }
    Ok(())
}
pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().expect("spark_bdd mutex poisoned")
}
