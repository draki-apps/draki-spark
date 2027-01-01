//! Context ring, view modes, and drawer actions declared by plugin manifests.

use std::path::Path;

use spark_plugin_host::PluginManifest;

use super::PluginHub;
use super::surface_match::{action_matches, ring_tools_for, trigger_matches};

pub use super::surface_match::{DrawerActionSpec, RingTool};

impl PluginHub {
    pub fn view_modes_for_trigger(&self, trigger: &str) -> Option<(String, Vec<(String, String)>)> {
        view_modes_from_manifests(&self.enabled_manifests(), trigger)
    }

    pub fn directory_ring_tools(&self, dir: &Path) -> Vec<RingTool> {
        ring_tools_from_manifests(&self.enabled_manifests(), dir)
    }

    pub fn context_actions_for_item(
        &self,
        kind: &str,
        path: &str,
        url: Option<&str>,
    ) -> Vec<DrawerActionSpec> {
        context_actions_from_manifests(&self.enabled_manifests(), kind, path, url)
    }

    fn enabled_manifests(&self) -> Vec<PluginManifest> {
        let Some(host) = &self.wasm else {
            return Vec::new();
        };
        host.loaded_manifests()
            .into_iter()
            .filter(|manifest| host.is_enabled(&manifest.id))
            .collect()
    }
}

pub(crate) fn view_modes_from_manifests(
    manifests: &[PluginManifest],
    trigger: &str,
) -> Option<(String, Vec<(String, String)>)> {
    let manifest = manifests
        .iter()
        .find(|manifest| trigger_matches(manifest, trigger))?;
    let views = manifest.views.clone()?;
    if views.modes.is_empty() {
        return None;
    }
    let default_id = if views.modes.iter().any(|mode| mode.id == views.default) {
        views.default
    } else {
        views.modes[0].id.clone()
    };
    Some((
        default_id,
        views
            .modes
            .into_iter()
            .map(|mode| (mode.id, mode.label))
            .collect(),
    ))
}

pub(crate) fn ring_tools_from_manifests(manifests: &[PluginManifest], dir: &Path) -> Vec<RingTool> {
    let mut tools = vec![RingTool {
        id: "files".into(),
        label: "Files".into(),
        keyword: String::new(),
        tab_order: 10,
    }];
    let mut extras: Vec<RingTool> = manifests
        .iter()
        .flat_map(|manifest| ring_tools_for(manifest, dir))
        .collect();
    extras.sort_by(|left, right| {
        left.tab_order
            .cmp(&right.tab_order)
            .then(left.label.cmp(&right.label))
            .then(left.keyword.cmp(&right.keyword))
    });
    tools.extend(extras);
    tools
}

pub(crate) fn context_actions_from_manifests(
    manifests: &[PluginManifest],
    kind: &str,
    path: &str,
    url: Option<&str>,
) -> Vec<DrawerActionSpec> {
    let kind = if kind == "folder" { "directory" } else { kind };
    let extension = Path::new(path)
        .extension()
        .and_then(|ext| ext.to_str())
        .map(|ext| ext.to_ascii_lowercase());
    manifests
        .iter()
        .flat_map(|manifest| {
            manifest
                .provides
                .context_actions
                .iter()
                .filter(|action| action_matches(action, kind, extension.as_deref(), url))
                .map(|action| DrawerActionSpec {
                    plugin_id: manifest.id.clone(),
                    entry_id: action.id.clone(),
                    label: action.label.clone(),
                    action_id: action.action_id.clone().unwrap_or_default(),
                    icon_key: action.icon_key.clone().unwrap_or_default(),
                })
        })
        .collect()
}
