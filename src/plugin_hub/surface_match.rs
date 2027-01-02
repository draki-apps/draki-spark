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

/// Resolves directory context switch-ring tools purely from plugin manifest `[context]` metadata.
pub(super) fn ring_tools_for(manifest: &PluginManifest, dir: &Path) -> Vec<RingTool> {
    let Some(context) = &manifest.context else {
        return Vec::new();
    };
    let has_directory_scope = context.scopes.iter().any(|scope| scope == "directory");
    if !has_directory_scope && context.filenames.is_empty() {
        return Vec::new();
    }
    if context.filenames.is_empty() {
        return vec![RingTool {
            id: manifest.trigger.clone(),
            label: manifest.name.clone(),
            keyword: manifest.trigger.clone(),
            tab_order: context.tab_order,
        }];
    }

    let mut tools: Vec<RingTool> = Vec::new();
    for (index, filename) in context.filenames.iter().enumerate() {
        if !is_safe_manifest_filename(filename) || !dir.join(filename).is_file() {
            continue;
        }
        let keyword = if index == 0 {
            manifest.trigger.clone()
        } else {
            manifest
                .aliases
                .get(index - 1)
                .cloned()
                .unwrap_or_else(|| manifest.trigger.clone())
        };
        if tools.iter().any(|existing| existing.id == keyword) {
            continue;
        }
        let label = if keyword == manifest.trigger {
            manifest.name.clone()
        } else {
            keyword.clone()
        };
        tools.push(RingTool {
            id: keyword.clone(),
            label,
            keyword,
            tab_order: context.tab_order,
        });
    }
    tools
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

pub(super) fn is_safe_manifest_filename(name: &str) -> bool {
    let trimmed = name.trim();
    !trimmed.is_empty()
        && trimmed != "."
        && !trimmed.contains("..")
        && !trimmed.contains(['/', '\\'])
        && !trimmed.chars().any(char::is_control)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manifest(json: &str) -> PluginManifest {
        serde_json::from_str(json).expect("manifest json")
    }

    #[test]
    fn third_party_directory_manifest_joins_ring_without_hardcoded_ids() {
        let dir = std::env::temp_dir().join(format!("spark-surface-match-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("pyproject.toml"), b"[project]\n").unwrap();

        let todo = manifest(
            r#"{"id":"todo-scan","name":"TODO Scan","version":"0","description":"","entry":"a.wasm","trigger":"todo","icon_key":"search","accent_hex":"10B981","placeholder":"","context":{"scopes":["directory"],"tab_order":20}}"#,
        );
        let py = manifest(
            r#"{"id":"py-tools","name":"Python Tools","version":"0","description":"","entry":"a.wasm","trigger":"py","icon_key":"code","accent_hex":"3B82F6","placeholder":"","context":{"scopes":["directory"],"filenames":["pyproject.toml"],"tab_order":8}}"#,
        );
        let ruby = manifest(
            r#"{"id":"ruby-tools","name":"Ruby Tools","version":"0","description":"","entry":"a.wasm","trigger":"rb","icon_key":"code","accent_hex":"EF4444","placeholder":"","context":{"scopes":["directory"],"filenames":["Gemfile"],"tab_order":12}}"#,
        );

        assert_eq!(ring_tools_for(&todo, &dir).len(), 1);
        assert_eq!(ring_tools_for(&todo, &dir)[0].id, "todo");
        assert_eq!(ring_tools_for(&py, &dir)[0].id, "py");
        assert!(ring_tools_for(&ruby, &dir).is_empty());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn multi_filename_manifest_pairs_trigger_and_alias_generically() {
        let dir = std::env::temp_dir().join(format!("spark-surface-pair-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("package.json"), b"{}").unwrap();

        let multi = manifest(
            r#"{"id":"custom-deps","name":"Custom Deps","version":"0","description":"","entry":"a.wasm","trigger":"cdep","aliases":["jsdep"],"icon_key":"package","accent_hex":"F59E0B","placeholder":"","context":{"scopes":["selection"],"filenames":["Cargo.toml","package.json"],"tab_order":15}}"#,
        );
        let tools = ring_tools_for(&multi, &dir);
        assert_eq!(tools.len(), 1);
        assert_eq!(tools[0].id, "jsdep");
        assert_eq!(tools[0].keyword, "jsdep");

        let _ = std::fs::remove_dir_all(&dir);
    }
}
