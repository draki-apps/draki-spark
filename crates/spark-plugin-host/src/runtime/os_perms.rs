//! Enabled-plugin views over [`PluginManifest::effective_os_permissions`].

use std::collections::HashMap;
use std::sync::Arc;

use super::setup::{current_os, lock, trigger_matches};
use super::{PluginEntry, WasmPluginHost, entry_enabled};

impl WasmPluginHost {
    /// Enabled plugin whose trigger or alias matches, plus the required OS permissions.
    ///
    /// `None` when no enabled plugin owns `trigger` or it requires nothing.
    pub fn required_os_permissions_for_trigger(
        &self,
        trigger: &str,
    ) -> Option<(String, String, Vec<String>)> {
        let trigger = trigger.trim();
        if trigger.is_empty() {
            return None;
        }
        let os = current_os();
        let mut matched: Vec<Arc<PluginEntry>> = {
            let plugins = lock(&self.inner.plugins);
            let overrides = lock(&self.inner.user_overrides);
            plugins
                .iter()
                .filter(|entry| {
                    entry_enabled(entry, &overrides, os)
                        && trigger_matches(&entry.record.manifest, Some(trigger))
                })
                .cloned()
                .collect()
        };
        matched.sort_by(|left, right| left.record.manifest.id.cmp(&right.record.manifest.id));
        let entry = matched.into_iter().next()?;
        let (required, _) = entry.record.manifest.effective_os_permissions();
        if required.is_empty() {
            return None;
        }
        Some((
            entry.record.manifest.id.clone(),
            entry.record.manifest.name.clone(),
            required,
        ))
    }

    /// Permission id to sorted plugin names of enabled consumers (required or optional).
    pub fn os_permission_consumers(&self) -> HashMap<String, Vec<String>> {
        let os = current_os();
        let enabled: Vec<Arc<PluginEntry>> = {
            let plugins = lock(&self.inner.plugins);
            let overrides = lock(&self.inner.user_overrides);
            plugins
                .iter()
                .filter(|entry| entry_enabled(entry, &overrides, os))
                .cloned()
                .collect()
        };
        let mut map: HashMap<String, Vec<String>> = HashMap::new();
        for entry in enabled {
            let manifest = &entry.record.manifest;
            let (required, optional) = manifest.effective_os_permissions();
            for permission in required.into_iter().chain(optional) {
                map.entry(permission)
                    .or_default()
                    .push(manifest.name.clone());
            }
        }
        for labels in map.values_mut() {
            labels.sort();
            labels.dedup();
        }
        map
    }
}
