//! Static plugin manifests. Parsing them does not compile or instantiate Wasm.

use std::fs;
use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::permissions::PermissionGuard;

const MANIFEST_FILE: &str = "spark-plugin.toml";

fn default_debounce_ms() -> u64 {
    180
}

fn default_memory_mb() -> u64 {
    64
}

/// Network and memory caps declared by a plugin.
#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
pub struct PluginPermissions {
    #[serde(default)]
    pub allowed_domains: Vec<String>,
    #[serde(default = "default_memory_mb")]
    pub max_memory_mb: u64,
}

impl Default for PluginPermissions {
    fn default() -> Self {
        Self {
            allowed_domains: Vec::new(),
            max_memory_mb: default_memory_mb(),
        }
    }
}

/// On-disk identity of a data-only plugin. Enough to route triggers before Wasm starts.
#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
pub struct PluginManifest {
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: String,
    pub entry: String,
    pub trigger: String,
    #[serde(default)]
    pub aliases: Vec<String>,
    #[serde(default)]
    pub global: bool,
    pub icon_key: String,
    pub accent_hex: String,
    pub placeholder: String,
    #[serde(default = "default_debounce_ms")]
    pub debounce_ms: u64,
    #[serde(default)]
    pub permissions: PluginPermissions,
}

impl PluginManifest {
    pub fn to_trigger_meta(&self) -> spark_core::PluginTriggerMeta {
        spark_core::PluginTriggerMeta {
            plugin_id: self.id.clone(),
            name: self.name.clone(),
            trigger: self.trigger.clone(),
            icon_key: self.icon_key.clone(),
            accent_hex: self.accent_hex.clone(),
            placeholder: self.placeholder.clone(),
            debounce_ms: self.debounce_ms,
        }
    }

    pub fn to_trigger_metas(&self) -> Vec<spark_core::PluginTriggerMeta> {
        let mut metas = vec![self.to_trigger_meta()];
        for alias in &self.aliases {
            let trimmed = alias.trim();
            if trimmed.is_empty()
                || metas
                    .iter()
                    .any(|meta| meta.trigger.eq_ignore_ascii_case(trimmed))
            {
                continue;
            }
            metas.push(spark_core::PluginTriggerMeta {
                plugin_id: self.id.clone(),
                name: self.name.clone(),
                trigger: trimmed.to_string(),
                icon_key: self.icon_key.clone(),
                accent_hex: self.accent_hex.clone(),
                placeholder: self.placeholder.clone(),
                debounce_ms: self.debounce_ms,
            });
        }
        metas
    }

    pub fn permission_guard(&self) -> PermissionGuard {
        PermissionGuard::new(self.permissions.allowed_domains.iter().cloned())
    }
}

/// A manifest plus the Wasm file it will load on first use.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginRecord {
    pub manifest: PluginManifest,
    pub manifest_path: PathBuf,
    pub wasm_path: PathBuf,
}

/// Loads every `spark-plugin.toml` directly inside `dirs` or one level down.
pub fn discover_plugins(dirs: &[PathBuf]) -> Vec<PluginRecord> {
    let mut found = Vec::new();
    for dir in dirs {
        collect_dir(dir, &mut found);
    }
    found.sort_by(|left, right| left.manifest.id.cmp(&right.manifest.id));
    found
}

pub fn load_plugin_path(path: &Path) -> Result<PluginRecord, String> {
    let manifest_path = if path.is_dir() {
        path.join(MANIFEST_FILE)
    } else {
        path.to_path_buf()
    };
    load_manifest_file(&manifest_path)
}

fn collect_dir(dir: &Path, out: &mut Vec<PluginRecord>) {
    let direct = dir.join(MANIFEST_FILE);
    if direct.is_file()
        && let Ok(record) = load_manifest_file(&direct)
    {
        push_unique(out, record);
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let nested = path.join(MANIFEST_FILE);
        if nested.is_file()
            && let Ok(record) = load_manifest_file(&nested)
        {
            push_unique(out, record);
        }
    }
}

fn push_unique(out: &mut Vec<PluginRecord>, record: PluginRecord) {
    if out
        .iter()
        .any(|existing| existing.manifest.id == record.manifest.id)
    {
        return;
    }
    out.push(record);
}

fn load_manifest_file(path: &Path) -> Result<PluginRecord, String> {
    let text = fs::read_to_string(path).map_err(|err| format!("read {}: {err}", path.display()))?;
    let manifest: PluginManifest =
        toml::from_str(&text).map_err(|err| format!("parse {}: {err}", path.display()))?;
    if manifest.id.trim().is_empty()
        || manifest.trigger.trim().is_empty()
        || manifest.entry.trim().is_empty()
    {
        return Err(format!(
            "{} is missing id, trigger, or entry",
            path.display()
        ));
    }
    let wasm_path = resolve_wasm_path(path, manifest.entry.trim());
    Ok(PluginRecord {
        manifest,
        manifest_path: path.to_path_buf(),
        wasm_path,
    })
}

fn resolve_wasm_path(manifest_path: &Path, entry: &str) -> PathBuf {
    let entry_path = PathBuf::from(entry);
    if entry_path.is_absolute() {
        return entry_path;
    }
    let base = manifest_path.parent().unwrap_or(Path::new("."));
    let direct = base.join(&entry_path);
    if direct.is_file() {
        return direct;
    }
    let release = base
        .join("target")
        .join("wasm32-wasip2")
        .join("release")
        .join(&entry_path);
    if release.is_file() {
        return release;
    }
    let debug = base
        .join("target")
        .join("wasm32-wasip2")
        .join("debug")
        .join(&entry_path);
    if debug.is_file() {
        return debug;
    }
    direct
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r##"
id = "github"
name = "GitHub"
version = "0.1.0"
description = "Search GitHub repositories, issues, and pull requests"
entry = "spark_plugin_github.wasm"
trigger = "gh"
icon_key = "github"
accent_hex = "#24292F"
placeholder = "Search GitHub repos or type issue:<query>..."
debounce_ms = 180

[permissions]
allowed_domains = ["api.github.com"]
max_memory_mb = 64
"##;

    #[test]
    fn parses_trigger_metadata_without_wasm() {
        let dir = tempfile::tempdir().unwrap();
        let manifest_path = dir.path().join("spark-plugin.toml");
        fs::write(&manifest_path, SAMPLE).unwrap();
        let record = load_plugin_path(dir.path()).unwrap();
        assert_eq!(record.manifest.id, "github");
        assert_eq!(record.manifest.permissions.max_memory_mb, 64);
        assert_eq!(
            record.manifest.permissions.allowed_domains,
            vec!["api.github.com".to_string()]
        );
        let meta = record.manifest.to_trigger_meta();
        assert_eq!(meta.trigger, "gh");
        assert_eq!(meta.debounce_ms, 180);
        assert_eq!(meta.accent_hex, "#24292F");
        let found = discover_plugins(&[dir.path().to_path_buf()]);
        assert_eq!(found.len(), 1);
        assert!(!found[0].wasm_path.exists());
    }

    #[test]
    fn prefers_wasm_beside_manifest_then_release_target() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("spark-plugin.toml"), SAMPLE).unwrap();
        let release = dir
            .path()
            .join("target/wasm32-wasip2/release/spark_plugin_github.wasm");
        fs::create_dir_all(release.parent().unwrap()).unwrap();
        fs::write(&release, b"release").unwrap();
        let found = discover_plugins(&[dir.path().to_path_buf()]);
        assert_eq!(found[0].wasm_path, release);

        fs::write(dir.path().join("spark_plugin_github.wasm"), b"direct").unwrap();
        let found = discover_plugins(&[dir.path().to_path_buf()]);
        assert_eq!(
            found[0].wasm_path,
            dir.path().join("spark_plugin_github.wasm")
        );
    }
}
