use std::collections::BTreeMap;
use std::path::Path;

use anyhow::{Context, bail};

use super::{GITHUB_SECRET_ACCOUNT, HostSecretBackend};

pub(crate) fn save_github_token_with(
    token: &str,
    data_dir: &Path,
    marker_path: &Path,
    plugin_id: &str,
    service: &str,
    secrets: &dyn HostSecretBackend,
) -> anyhow::Result<()> {
    let trimmed = token.trim();
    if trimmed.is_empty() {
        bail!("GitHub token must not be empty");
    }
    secrets
        .set_secret(service, GITHUB_SECRET_ACCOUNT, trimmed)
        .context("save GitHub token to OS secret store")?;
    scrub_legacy_github_kv(&data_dir.join("plugin-data"), plugin_id);
    if let Some(parent) = marker_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(marker_path, b"1\n")?;
    Ok(())
}

pub(crate) fn clear_github_token_with(
    data_dir: &Path,
    marker_path: &Path,
    plugin_id: &str,
    service: &str,
    secrets: &dyn HostSecretBackend,
) -> anyhow::Result<()> {
    secrets
        .delete_secret(service, GITHUB_SECRET_ACCOUNT)
        .context("delete GitHub token from OS secret store")?;
    scrub_legacy_github_kv(&data_dir.join("plugin-data"), plugin_id);
    if marker_path.exists() {
        let _ = std::fs::remove_file(marker_path);
    }
    Ok(())
}

pub(crate) fn has_github_token_with(
    data_dir: &Path,
    marker_path: &Path,
    plugin_id: &str,
    service: &str,
    secrets: &dyn HostSecretBackend,
) -> bool {
    migrate_legacy_github_kv(&data_dir.join("plugin-data"), plugin_id, service, secrets);
    match secrets.has_secret(service, GITHUB_SECRET_ACCOUNT) {
        Ok(true) => {
            if let Some(parent) = marker_path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            let _ = std::fs::write(marker_path, b"1\n");
            true
        }
        Ok(false) => {
            if marker_path.exists() {
                let _ = std::fs::remove_file(marker_path);
            }
            false
        }
        Err(_) => marker_path.is_file(),
    }
}

fn candidate_plugin_ids(plugin_id: &str) -> Vec<&str> {
    if plugin_id == "github" {
        vec!["github"]
    } else {
        vec![plugin_id, "github"]
    }
}

fn migrate_legacy_github_kv(
    plugin_data_dir: &Path,
    plugin_id: &str,
    service: &str,
    secrets: &dyn HostSecretBackend,
) {
    for candidate in candidate_plugin_ids(plugin_id) {
        let kv_path = plugin_data_dir.join(candidate).join("kv.json");
        let Ok(bytes) = std::fs::read(&kv_path) else {
            continue;
        };
        let Ok(mut map) = serde_json::from_slice::<BTreeMap<String, String>>(&bytes) else {
            continue;
        };
        if !map.contains_key("github_token") && !map.contains_key("token") {
            continue;
        }
        let legacy = map
            .remove("github_token")
            .or_else(|| map.remove("token"))
            .unwrap_or_default();
        map.remove("token");
        let trimmed = legacy.trim();
        let already = secrets
            .has_secret(service, GITHUB_SECRET_ACCOUNT)
            .unwrap_or(false);
        if !trimmed.is_empty()
            && !already
            && secrets
                .set_secret(service, GITHUB_SECRET_ACCOUNT, trimmed)
                .is_err()
        {
            continue;
        }
        persist_or_remove_kv(&kv_path, &map);
    }
}

fn scrub_legacy_github_kv(plugin_data_dir: &Path, plugin_id: &str) {
    for candidate in candidate_plugin_ids(plugin_id) {
        let kv_path = plugin_data_dir.join(candidate).join("kv.json");
        let Ok(bytes) = std::fs::read(&kv_path) else {
            continue;
        };
        let Ok(mut map) = serde_json::from_slice::<BTreeMap<String, String>>(&bytes) else {
            continue;
        };
        let removed_gh = map.remove("github_token").is_some();
        let removed_tok = map.remove("token").is_some();
        if removed_gh || removed_tok {
            persist_or_remove_kv(&kv_path, &map);
        }
    }
}

fn persist_or_remove_kv(kv_path: &Path, map: &BTreeMap<String, String>) {
    if map.is_empty() {
        let _ = std::fs::remove_file(kv_path);
        return;
    }
    if let Ok(bytes) = serde_json::to_vec_pretty(map) {
        let _ = std::fs::write(kv_path, bytes);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(kv_path, std::fs::Permissions::from_mode(0o600));
        }
    }
}
