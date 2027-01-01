//! Enabled-plugin views over [`PluginManifest::effective_os_permissions`].

use std::collections::HashMap;

use super::WasmPluginHost;
use super::setup::trigger_matches;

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
        let manifest = self.loaded_manifests().into_iter().find(|manifest| {
            self.is_enabled(&manifest.id) && trigger_matches(manifest, Some(trigger))
        })?;
        let (required, _) = manifest.effective_os_permissions();
        if required.is_empty() {
            return None;
        }
        Some((manifest.id, manifest.name, required))
    }

    /// Permission id to sorted plugin names of enabled consumers (required or optional).
    pub fn os_permission_consumers(&self) -> HashMap<String, Vec<String>> {
        let mut map: HashMap<String, Vec<String>> = HashMap::new();
        for manifest in self.loaded_manifests() {
            if !self.is_enabled(&manifest.id) {
                continue;
            }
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
