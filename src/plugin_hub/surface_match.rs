use std::path::Path;

use spark_plugin_host::{ContextActionManifest, PluginManifest};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RingTool {
    pub id: String,
    pub label: String,
    pub keyword: String,
    pub tab_order: i32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DrawerActionSpec {
    pub plugin_id: String,
    pub entry_id: String,
    pub label: String,
    pub action_id: String,
    pub icon_key: String,
}

pub(super) fn ring_tools_for(manifest: &PluginManifest, dir: &Path) -> Vec<RingTool> {
    if manifest.id == "pkg-registry" {
        return pkg_tools(manifest, dir);
    }
    let Some(context) = &manifest.context else {
        return Vec::new();
    };
    let directory = context.scopes.iter().any(|scope| scope == "directory");
    let names_ok = context.filenames.is_empty()
        || context
            .filenames
            .iter()
            .any(|name| dir.join(name).is_file());
    if !directory || !names_ok {
        return Vec::new();
    }
    vec![RingTool {
        id: manifest.trigger.clone(),
        label: manifest.name.clone(),
        keyword: manifest.trigger.clone(),
        tab_order: context.tab_order,
    }]
}

fn pkg_tools(manifest: &PluginManifest, dir: &Path) -> Vec<RingTool> {
    let order = manifest
        .context
        .as_ref()
        .map(|ctx| ctx.tab_order)
        .unwrap_or(15);
    let mut tools = Vec::new();
    if dir.join("Cargo.toml").is_file() {
        tools.push(tool("crate", "Crates", "crate", order));
    }
    if dir.join("package.json").is_file() {
        tools.push(tool("npm", "npm", "npm", order));
    }
    tools
}

fn tool(id: &str, label: &str, keyword: &str, tab_order: i32) -> RingTool {
    RingTool {
        id: id.into(),
        label: label.into(),
        keyword: keyword.into(),
        tab_order,
    }
}

pub(super) fn trigger_matches(manifest: &PluginManifest, trigger: &str) -> bool {
    let trigger = trigger.trim();
    !trigger.is_empty()
        && (manifest.trigger.eq_ignore_ascii_case(trigger)
            || manifest.id.eq_ignore_ascii_case(trigger)
            || manifest
                .aliases
                .iter()
                .any(|alias| alias.eq_ignore_ascii_case(trigger)))
}

pub(super) fn action_matches(
    action: &ContextActionManifest,
    kind: &str,
    extension: Option<&str>,
    _url: Option<&str>,
) -> bool {
    if !action
        .targets
        .iter()
        .any(|target| target.eq_ignore_ascii_case(kind))
    {
        return false;
    }
    if action.extensions.is_empty() {
        return true;
    }
    if matches!(kind, "url" | "browser-tab") {
        return false;
    }
    let Some(extension) = extension else {
        return false;
    };
    action.extensions.iter().any(|candidate| {
        candidate
            .trim()
            .trim_start_matches('.')
            .eq_ignore_ascii_case(extension)
    })
}
