//! Precompiled per-plugin metadata for zero-allocation hot-path trigger and global matching.

use std::collections::HashMap;
use std::time::Duration;

use spark_core::PluginTriggerMeta;

use crate::manifest::{CompiledGlobalMatch, PluginRecord};
use crate::permissions::PermissionGuard;

use super::cache::CompileCell;
use super::dispatch::execute_timeout_for;
use super::providers::override_key;
use super::setup::memory_limit_bytes;

pub(super) struct PluginEntry {
    pub record: PluginRecord,
    pub id_key: String,
    pub trigger_lower: String,
    pub aliases_lower: Vec<String>,
    pub trigger_metas: Vec<PluginTriggerMeta>,
    pub compiled_global_match: Option<CompiledGlobalMatch>,
    pub default_macos: bool,
    pub default_linux: bool,
    pub default_windows: bool,
    pub execute_timeout: Duration,
    pub guard: PermissionGuard,
    pub memory_bytes: usize,
    pub compile_cell: CompileCell,
}

impl PluginEntry {
    pub(super) fn from_record(record: PluginRecord, compile_cell: CompileCell) -> Self {
        let manifest = &record.manifest;
        let id_key = override_key(&manifest.id);
        let trigger_lower = manifest.trigger.trim().to_ascii_lowercase();
        let aliases_lower = manifest
            .aliases
            .iter()
            .map(|alias| alias.trim().to_ascii_lowercase())
            .filter(|alias| !alias.is_empty())
            .collect();
        let trigger_metas = manifest.to_trigger_metas();
        let compiled_global_match = manifest
            .global_match
            .as_ref()
            .map(CompiledGlobalMatch::compile);
        let default_macos = manifest.is_enabled_by_default_on("macos");
        let default_linux = manifest.is_enabled_by_default_on("linux");
        let default_windows = manifest.is_enabled_by_default_on("windows");
        let execute_timeout = execute_timeout_for(manifest);
        let memory_bytes = memory_limit_bytes(manifest.permissions.max_memory_mb);
        let guard = manifest.permission_guard();
        Self {
            record,
            id_key,
            trigger_lower,
            aliases_lower,
            trigger_metas,
            compiled_global_match,
            default_macos,
            default_linux,
            default_windows,
            execute_timeout,
            guard,
            memory_bytes,
            compile_cell,
        }
    }

    pub(super) fn is_default_enabled_on(&self, os: &str) -> bool {
        match os {
            "macos" => self.default_macos,
            "linux" => self.default_linux,
            "windows" => self.default_windows,
            other => self.record.manifest.is_enabled_by_default_on(other),
        }
    }

    pub(super) fn matches_explicit_trigger(&self, trimmed_trigger: &str) -> bool {
        !trimmed_trigger.is_empty()
            && (self.trigger_lower.eq_ignore_ascii_case(trimmed_trigger)
                || self.id_key.eq_ignore_ascii_case(trimmed_trigger)
                || self
                    .aliases_lower
                    .iter()
                    .any(|alias| alias.eq_ignore_ascii_case(trimmed_trigger)))
    }
}

pub(super) fn entry_enabled(
    entry: &PluginEntry,
    overrides: &HashMap<String, bool>,
    os: &str,
) -> bool {
    overrides
        .get(&entry.id_key)
        .copied()
        .unwrap_or_else(|| entry.is_default_enabled_on(os))
}
