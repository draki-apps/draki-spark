use std::fs::OpenOptions;
use std::io::Write;
use std::sync::atomic::{AtomicU64, Ordering};

use super::*;

const MAX_STATE_FILE_BYTES: u64 = 1024 * 1024;
static STATE_TMP_SEQ: AtomicU64 = AtomicU64::new(1);

pub(super) fn wasm_card(manifest: &PluginManifest, enabled: bool) -> PluginCard {
    let domains = if manifest.permissions.allowed_domains.is_empty() {
        "wasm · offline".to_string()
    } else {
        format!("wasm · {}", manifest.permissions.allowed_domains.join(", "))
    };
    PluginCard {
        id: manifest.id.clone(),
        name: manifest.name.clone(),
        trigger: manifest.trigger.clone(),
        description: manifest.description.clone(),
        domains,
        permissions: format_permission_badges(manifest),
        category: "wasm".to_string(),
        enabled,
    }
}

pub(super) fn format_permission_badges(manifest: &PluginManifest) -> String {
    let badges = manifest.permission_badges();
    if badges.is_empty() {
        "No host permissions".to_string()
    } else {
        badges.join(" · ")
    }
}

pub(super) fn load_core_and_wasm_state(
    config_dir: &Path,
    wasm: Option<&Arc<WasmPluginHost>>,
) -> BTreeMap<String, bool> {
    let persisted = read_state_map(&config_dir.join(STATE_FILE));
    let mut core_and_wasm = BTreeMap::new();
    for cap in CORE_CAPABILITIES {
        let enabled = persisted.get(cap.id).copied().unwrap_or(true);
        core_and_wasm.insert(cap.id.to_string(), enabled);
    }
    if let Some(host) = wasm {
        for manifest in host.loaded_manifests() {
            if let Some(enabled) = persisted.get(&manifest.id).copied() {
                host.set_enabled(&manifest.id, enabled);
            }
            let enabled = host.is_enabled(&manifest.id);
            core_and_wasm.insert(manifest.id.clone(), enabled);
        }
    }
    core_and_wasm
}

fn is_symlink(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|meta| meta.file_type().is_symlink())
}

fn read_bounded_regular_file(path: &Path, max_bytes: u64) -> Option<Vec<u8>> {
    let meta = std::fs::symlink_metadata(path).ok()?;
    if !meta.file_type().is_file() || meta.len() > max_bytes {
        return None;
    }
    std::fs::read(path).ok()
}

/// Explicit user toggles. `overrides` wins, then a legacy `disabled` list, then flat bools.
pub(super) fn read_state_map(path: &Path) -> BTreeMap<String, bool> {
    let Some(bytes) = read_bounded_regular_file(path, MAX_STATE_FILE_BYTES) else {
        return BTreeMap::new();
    };
    let Ok(value) = serde_json::from_slice::<serde_json::Value>(&bytes) else {
        return BTreeMap::new();
    };
    let Some(map) = value.as_object() else {
        return BTreeMap::new();
    };
    let mut explicit = BTreeMap::new();
    for (key, val) in map {
        if key == "overrides" || key == "disabled" {
            continue;
        }
        if let Some(flag) = val.as_bool() {
            explicit.insert(key.clone(), flag);
        }
    }
    if let Some(disabled) = map.get("disabled").and_then(|value| value.as_array()) {
        for id in disabled {
            if let Some(id) = id.as_str() {
                explicit.insert(id.to_string(), false);
            }
        }
    }
    if let Some(overrides) = map.get("overrides").and_then(|value| value.as_object()) {
        for (key, val) in overrides {
            if let Some(flag) = val.as_bool() {
                explicit.insert(key.clone(), flag);
            }
        }
    }
    explicit
}

pub(super) fn persist_state_entry(path: &Path, id: &str, enabled: bool) -> anyhow::Result<()> {
    if is_symlink(path) {
        anyhow::bail!(
            "refusing to write plugin state through symlink {}",
            path.display()
        );
    }
    let mut merged: serde_json::Map<String, serde_json::Value> =
        read_bounded_regular_file(path, MAX_STATE_FILE_BYTES)
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .and_then(|value: serde_json::Value| value.as_object().cloned())
            .unwrap_or_default();
    merged.insert(id.to_string(), serde_json::Value::Bool(enabled));
    let overrides = merged
        .entry("overrides".to_string())
        .or_insert_with(|| serde_json::Value::Object(serde_json::Map::new()));
    if !overrides.is_object() {
        *overrides = serde_json::Value::Object(serde_json::Map::new());
    }
    if let Some(object) = overrides.as_object_mut() {
        object.insert(id.to_string(), serde_json::Value::Bool(enabled));
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let bytes = serde_json::to_vec_pretty(&merged).context("encode plugin toggles")?;
    let file_name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| STATE_FILE.to_string());
    let seq = STATE_TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp = path.with_file_name(format!("{file_name}.{}.{seq}.tmp", std::process::id()));
    let write_res = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&tmp)
        .and_then(|mut file| file.write_all(&bytes).and_then(|()| file.flush()));
    if let Err(err) = write_res {
        let _ = std::fs::remove_file(&tmp);
        return Err(err).with_context(|| format!("write {}", tmp.display()));
    }
    if let Err(err) = std::fs::rename(&tmp, path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(err).with_context(|| format!("rename {}", path.display()));
    }
    Ok(())
}

pub(super) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

pub(super) fn seed_fixture_context(wasm: Option<&Arc<WasmPluginHost>>) -> ActiveContext {
    let Some(fixture) = spark_core::bdd_fixture::active() else {
        return empty_active_context();
    };
    if let Some(host) = wasm
        && let Some(tab) = fixture.active_browser_tab()
        && let Some(active) = spark_cap_browser::probe_active_tab_for_app(None, Some(&tab.browser))
    {
        host.set_active_browser_tab(Some(active));
    }
    if let Some(ctx) = fixture.active_context() {
        if let Some(host) = wasm {
            host.set_active_context(ctx.clone());
        }
        return ctx;
    }
    empty_active_context()
}

pub(super) fn empty_active_context() -> ActiveContext {
    ActiveContext {
        provider_id: String::new(),
        source_app: String::new(),
        source_bundle_id: String::new(),
        source_pid: None,
        active_dir: None,
        selected_files: Vec::new(),
    }
}
