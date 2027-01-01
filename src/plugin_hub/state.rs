use super::*;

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

/// Explicit user toggles. `overrides` wins, then a legacy `disabled` list, then flat bools.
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
    let mut merged: serde_json::Map<String, serde_json::Value> = std::fs::read(path)
        .ok()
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

pub(super) fn wasm_active_context(
    active_dir: Option<PathBuf>,
    selected_files: Vec<PathBuf>,
) -> ActiveContext {
    ActiveContext {
        provider_id: String::new(),
        source_app: String::new(),
        source_bundle_id: String::new(),
        source_pid: None,
        active_dir,
        selected_files,
    }
}

pub(super) fn wasm_browser_tab(tab: &ActiveBrowserTab) -> spark_cap_browser::ActiveBrowserTab {
    spark_cap_browser::ActiveBrowserTab {
        browser_id: tab.browser_id.clone(),
        browser_name: tab.browser_name.clone(),
        bundle_id: tab.bundle_id.clone(),
        title: tab.title.clone(),
        url: tab.url.clone(),
    }
}

pub(super) fn wasm_backed_ids(
    wasm: Option<&Arc<WasmPluginHost>>,
    config_dir: &Path,
) -> HashSet<String> {
    let Some(host) = wasm else {
        return HashSet::new();
    };
    let ready = compiled_wasm_ids(config_dir);
    host.loaded_manifests()
        .into_iter()
        .map(|manifest| manifest.id.to_ascii_lowercase())
        .filter(|id| ready.contains(id))
        .collect()
}

fn compiled_wasm_ids(config_dir: &Path) -> HashSet<String> {
    let mut directories = vec![config_dir.join("plugins")];
    directories.push(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("plugins"));
    #[cfg(not(test))]
    {
        if let Some(home) = dirs::home_dir() {
            directories.push(home.join(".config").join("spark").join("plugins"));
        }
        if let Some(data) = dirs::data_dir() {
            directories.push(data.join("spark").join("plugins"));
        }
    }
    spark_plugin_host::discover_plugins(&directories)
        .into_iter()
        .filter(|record| record.wasm_path.is_file())
        .map(|record| record.manifest.id.to_ascii_lowercase())
        .collect()
}
