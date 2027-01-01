use super::*;

pub(super) fn wasm_card(manifest: PluginManifest, enabled: bool) -> PluginCard {
    let domains = if manifest.permissions.allowed_domains.is_empty() {
        "wasm · offline".to_string()
    } else {
        format!("wasm · {}", manifest.permissions.allowed_domains.join(", "))
    };
    PluginCard {
        id: manifest.id,
        name: manifest.name,
        trigger: manifest.trigger,
        description: manifest.description,
        domains,
        category: "wasm".to_string(),
        enabled,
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
            let enabled = persisted.get(&manifest.id).copied().unwrap_or(true);
            core_and_wasm.insert(manifest.id.clone(), enabled);
            host.set_enabled(&manifest.id, enabled);
        }
    }
    core_and_wasm
}
pub(super) fn read_state_map(path: &Path) -> BTreeMap<String, bool> {
    let Ok(bytes) = std::fs::read(path) else {
        return BTreeMap::new();
    };
    let Ok(value) = serde_json::from_slice::<serde_json::Value>(&bytes) else {
        return BTreeMap::new();
    };
    let Some(map) = value.as_object() else {
        return BTreeMap::new();
    };
    map.iter()
        .filter_map(|(key, val)| val.as_bool().map(|flag| (key.clone(), flag)))
        .collect()
}
pub(super) fn persist_state_entry(path: &Path, id: &str, enabled: bool) -> anyhow::Result<()> {
    let mut merged: BTreeMap<String, serde_json::Value> = std::fs::read(path)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default();
    merged.insert(id.to_string(), serde_json::Value::Bool(enabled));
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let bytes = serde_json::to_vec_pretty(&merged).context("encode plugin toggles")?;
    let file_name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| STATE_FILE.to_string());
    let tmp = path.with_file_name(format!("{file_name}.tmp"));
    std::fs::write(&tmp, &bytes).with_context(|| format!("write {}", tmp.display()))?;
    if let Err(err) = std::fs::rename(&tmp, path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(err).with_context(|| format!("rename {}", path.display()));
    }
    Ok(())
}
pub(super) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().expect("plugin hub mutex poisoned")
}
