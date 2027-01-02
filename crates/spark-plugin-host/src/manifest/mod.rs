//! Static plugin manifests. Parsing them does not compile or instantiate Wasm.

mod badges;
mod context_provider;
mod global_match;
mod os_permissions;
mod resolve;
mod surface;
pub(crate) mod validate;

use std::fs;
use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::permissions::{PermissionGuard, PluginPermissions};

pub use context_provider::ContextProviderCapabilityManifest;
pub(crate) use global_match::{CompiledGlobalMatch, PreparedQuery};
pub use global_match::{GlobalMatchManifest, MatchEnv};
pub use surface::{ContextActionManifest, ContextManifest, ViewModeManifest, ViewsManifest};

use resolve::resolve_wasm_path;

const MANIFEST_FILE: &str = "spark-plugin.toml";
const MAX_MANIFEST_BYTES: u64 = 256 * 1024;

fn default_debounce_ms() -> u64 {
    180
}

fn default_enabled_on() -> Vec<String> {
    vec![
        "macos".to_string(),
        "linux".to_string(),
        "windows".to_string(),
    ]
}

fn default_preview_priority() -> i32 {
    60
}

fn default_ocr_priority() -> i32 {
    50
}

/// File types a plugin can preview, and where that provider starts enabled.
#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
pub struct PreviewCapabilityManifest {
    #[serde(default)]
    pub platforms: Vec<String>,
    #[serde(default)]
    pub extensions: Vec<String>,
    #[serde(default)]
    pub filenames: Vec<String>,
    #[serde(default = "default_preview_priority")]
    pub priority: i32,
}

/// OCR provider contributed by a plugin.
#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
pub struct OcrCapabilityManifest {
    #[serde(default)]
    pub platforms: Vec<String>,
    #[serde(default = "default_ocr_priority")]
    pub priority: i32,
}

/// Optional host capabilities a plugin implements in the other direction.
#[derive(Debug, Clone, Deserialize, PartialEq, Eq, Default)]
pub struct PluginProvides {
    #[serde(default)]
    pub preview: Option<PreviewCapabilityManifest>,
    #[serde(default)]
    pub ocr: Option<OcrCapabilityManifest>,
    #[serde(default)]
    pub context_provider: Option<ContextProviderCapabilityManifest>,
    #[serde(default)]
    pub context_actions: Vec<ContextActionManifest>,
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
    pub priority: i32,
    #[serde(default = "default_enabled_on")]
    pub enabled_on: Vec<String>,
    #[serde(default)]
    pub permissions: PluginPermissions,
    #[serde(default)]
    pub provides: PluginProvides,
    #[serde(default)]
    pub global_match: Option<GlobalMatchManifest>,
    #[serde(default)]
    pub context: Option<ContextManifest>,
    #[serde(default)]
    pub views: Option<ViewsManifest>,
}

impl PluginManifest {
    pub fn to_trigger_meta(&self) -> spark_core::PluginTriggerMeta {
        spark_core::PluginTriggerMeta {
            plugin_id: self.id.clone(),
            name: self.name.clone(),
            trigger: self.trigger.trim().to_string(),
            icon_key: self.icon_key.clone(),
            accent_hex: self.accent_hex.clone(),
            placeholder: self.placeholder.clone(),
            debounce_ms: self.debounce_ms,
        }
    }

    pub fn to_trigger_metas(&self) -> Vec<spark_core::PluginTriggerMeta> {
        let mut metas = vec![self.to_trigger_meta()];
        for alias in self.aliases.iter().take(validate::MAX_ALIASES) {
            let trimmed = alias.trim();
            if trimmed.is_empty()
                || trimmed.len() > validate::MAX_TRIGGER_LEN
                || trimmed
                    .chars()
                    .any(|ch| ch.is_whitespace() || ch.is_control())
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
        PermissionGuard::from_manifest(&self.permissions)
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
    let meta = fs::metadata(path).map_err(|err| format!("stat {}: {err}", path.display()))?;
    if !meta.is_file() || meta.len() > MAX_MANIFEST_BYTES {
        return Err(format!(
            "{} is not a regular manifest within size limits",
            path.display()
        ));
    }
    let text = fs::read_to_string(path).map_err(|err| format!("read {}: {err}", path.display()))?;
    let manifest: PluginManifest =
        toml::from_str(&text).map_err(|err| format!("parse {}: {err}", path.display()))?;
    manifest
        .validate()
        .map_err(|err| format!("validate {}: {err}", path.display()))?;
    let wasm_path = resolve_wasm_path(path, manifest.entry.trim());
    Ok(PluginRecord {
        manifest,
        manifest_path: path.to_path_buf(),
        wasm_path,
    })
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_context;
