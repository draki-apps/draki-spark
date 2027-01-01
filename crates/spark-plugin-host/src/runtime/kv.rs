use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::Context;
use wasmtime::component::Component;

use super::HostInner;
use super::setup::lock;

impl HostInner {
    pub(super) async fn load_component(&self, path: &Path) -> anyhow::Result<Component> {
        if let Some(cached) = lock(&self.components).get(path).cloned() {
            return Ok(cached);
        }
        let engine = self.engine.clone();
        let wasm_path = path.to_path_buf();
        let component = tokio::task::spawn_blocking(move || -> anyhow::Result<Component> {
            let bytes = std::fs::read(&wasm_path)
                .with_context(|| format!("read wasm {}", wasm_path.display()))?;
            Component::from_binary(&engine, &bytes)
                .map_err(|err| anyhow::anyhow!("compile {}: {err:#}", wasm_path.display()))
        })
        .await
        .context("wasm compile task failed")??;
        lock(&self.components).insert(path.to_path_buf(), component.clone());
        Ok(component)
    }

    pub(super) fn kv_get(&self, plugin_id: &str, key: &str) -> Option<String> {
        let id = sanitize_id(plugin_id);
        let path = self.kv_path(&id);
        let mut guard = lock(&self.kv);
        if !guard.contains_key(&id) {
            guard.insert(id.clone(), read_kv_file(&path));
        }
        guard.get(&id)?.get(key).cloned()
    }

    pub(super) fn kv_set(&self, plugin_id: &str, key: &str, value: &str) -> Result<(), String> {
        if key.len() > 1_024 || value.len() > 65_536 {
            return Err("kv entry is too large".to_string());
        }
        let id = sanitize_id(plugin_id);
        let path = self.kv_path(&id);
        let snapshot = {
            let mut guard = lock(&self.kv);
            if !guard.contains_key(&id) {
                guard.insert(id.clone(), read_kv_file(&path));
            }
            let Some(map) = guard.get_mut(&id) else {
                return Err("kv map missing".to_string());
            };
            map.insert(key.to_string(), value.to_string());
            map.clone()
        };
        write_kv_file(&path, &snapshot)
    }

    pub(super) fn kv_path(&self, plugin_id: &str) -> PathBuf {
        self.data_dir.join(plugin_id).join("kv.json")
    }
}

fn read_kv_file(path: &Path) -> BTreeMap<String, String> {
    let Ok(bytes) = std::fs::read(path) else {
        return BTreeMap::new();
    };
    serde_json::from_slice(&bytes).unwrap_or_default()
}

fn write_kv_file(path: &Path, snapshot: &BTreeMap<String, String>) -> Result<(), String> {
    if let Some(parent) = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        std::fs::create_dir_all(parent).map_err(|err| err.to_string())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(parent, std::fs::Permissions::from_mode(0o700))
                .map_err(|err| err.to_string())?;
        }
    }
    let body = serde_json::to_vec_pretty(snapshot).map_err(|err| err.to_string())?;
    let mut file_name = path
        .file_name()
        .ok_or_else(|| format!("kv path has no file name: {}", path.display()))?
        .to_os_string();
    file_name.push(".tmp");
    let temporary = path.with_file_name(file_name);
    if let Err(err) = write_kv_temporary(&temporary, &body) {
        let _ = std::fs::remove_file(&temporary);
        return Err(err);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Err(err) =
            std::fs::set_permissions(&temporary, std::fs::Permissions::from_mode(0o600))
        {
            let _ = std::fs::remove_file(&temporary);
            return Err(err.to_string());
        }
    }
    if let Err(err) = std::fs::rename(&temporary, path) {
        let _ = std::fs::remove_file(&temporary);
        return Err(err.to_string());
    }
    Ok(())
}

fn write_kv_temporary(path: &Path, body: &[u8]) -> Result<(), String> {
    use std::io::Write;
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(path).map_err(|err| err.to_string())?;
    file.write_all(body).map_err(|err| err.to_string())?;
    Ok(())
}

fn sanitize_id(plugin_id: &str) -> String {
    let mut safe = String::with_capacity(plugin_id.len());
    for ch in plugin_id.chars() {
        if ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.') {
            safe.push(ch);
        } else {
            safe.push('_');
        }
    }
    if safe.is_empty() || safe == "." || safe == ".." {
        "plugin".to_string()
    } else {
        safe
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::{read_kv_file, sanitize_id, write_kv_file};

    #[test]
    fn sanitize_id_blocks_path_traversal() {
        assert_eq!(sanitize_id("spark-ai"), "spark-ai");
        assert_eq!(sanitize_id("../etc/passwd"), ".._etc_passwd");
        assert_eq!(sanitize_id(".."), "plugin");
        assert_eq!(sanitize_id("."), "plugin");
        assert_eq!(sanitize_id(""), "plugin");
    }

    #[cfg(unix)]
    #[test]
    fn kv_file_is_owner_only() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("plug").join("kv.json");
        let snapshot = BTreeMap::from([("token".to_string(), "secret".to_string())]);
        write_kv_file(&path, &snapshot).unwrap();
        let mode = std::fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600, "mode was {mode:o}");
        let parent_mode = std::fs::metadata(path.parent().unwrap())
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(
            parent_mode & 0o777,
            0o700,
            "parent mode was {parent_mode:o}"
        );
        assert!(!path.with_file_name("kv.json.tmp").exists());
        assert_eq!(
            read_kv_file(&path).get("token").map(String::as_str),
            Some("secret")
        );
    }
}
