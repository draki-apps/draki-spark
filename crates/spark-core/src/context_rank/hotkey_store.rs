use std::path::{Path, PathBuf};

use anyhow::{Context, bail};
use serde::{Deserialize, Serialize};

const HOTKEY_FILE: &str = "plugin_hotkeys.json";

/// Dedicated global hotkey that jumps straight into a plugin trigger.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginHotkeyBinding {
    pub plugin_id: String,
    pub label: String,
    pub trigger: String,
    pub shortcut: String,
    pub enabled: bool,
}

/// Persisted plugin hotkey table (`<config_dir>/plugin_hotkeys.json`).
#[derive(Debug, Clone)]
pub struct PluginHotkeyStore {
    path: PathBuf,
    bindings: Vec<PluginHotkeyBinding>,
}

impl PluginHotkeyStore {
    /// Loads bindings from disk, or seeds clipboard / snippets / AI presets.
    ///
    /// Clipboard is enabled. Its shortcut is `Alt+Cmd+V` on macOS and `Ctrl+Shift+V`
    /// elsewhere. Snippets (`Alt+Cmd+S`) and AI (`Alt+Cmd+G`) are present but disabled.
    pub fn load_or_default(config_dir: &Path) -> Self {
        let path = config_dir.join(HOTKEY_FILE);
        let bindings = std::fs::read_to_string(&path)
            .ok()
            .and_then(|raw| serde_json::from_str::<Vec<PluginHotkeyBinding>>(&raw).ok())
            .map(sanitize_bindings)
            .filter(|bindings| !bindings.is_empty())
            .unwrap_or_else(default_bindings);
        Self { path, bindings }
    }

    pub fn bindings(&self) -> &[PluginHotkeyBinding] {
        &self.bindings
    }

    pub fn enabled_bindings(&self) -> Vec<PluginHotkeyBinding> {
        self.bindings
            .iter()
            .filter(|binding| binding.enabled)
            .cloned()
            .collect()
    }

    /// Updates the shortcut and enabled flag for `plugin_id`, creating a row when needed.
    pub fn set_binding(
        &mut self,
        plugin_id: &str,
        shortcut: &str,
        enabled: bool,
    ) -> anyhow::Result<()> {
        let plugin_id = plugin_id.trim();
        let shortcut = shortcut.trim();
        if plugin_id.is_empty() {
            bail!("plugin_id must not be empty");
        }
        if shortcut.is_empty() {
            bail!("shortcut must not be empty");
        }

        let mut updated = self.clone();
        if let Some(existing) = updated
            .bindings
            .iter_mut()
            .find(|binding| binding.plugin_id == plugin_id)
        {
            existing.shortcut = shortcut.to_string();
            existing.enabled = enabled;
        } else {
            updated.bindings.push(PluginHotkeyBinding {
                plugin_id: plugin_id.to_string(),
                label: plugin_id.to_string(),
                trigger: format!("{plugin_id} "),
                shortcut: shortcut.to_string(),
                enabled,
            });
        }
        updated.persist()?;
        *self = updated;
        Ok(())
    }

    /// Maps a host hotkey id `plugin:<plugin_id>` to that plugin's trigger text.
    pub fn trigger_for_hotkey_id(&self, hotkey_id: &str) -> Option<&str> {
        let plugin_id = hotkey_id.strip_prefix("plugin:")?;
        if plugin_id.is_empty() {
            return None;
        }
        self.bindings
            .iter()
            .find(|binding| binding.plugin_id == plugin_id)
            .map(|binding| binding.trigger.as_str())
    }

    fn persist(&self) -> anyhow::Result<()> {
        if let Some(parent) = self.path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent).with_context(|| {
                format!(
                    "failed to create plugin hotkey directory {}",
                    parent.display()
                )
            })?;
        }
        let mut payload = serde_json::to_string_pretty(&self.bindings)
            .context("failed to serialize plugin hotkeys")?;
        payload.push('\n');
        std::fs::write(&self.path, payload.as_bytes()).with_context(|| {
            format!("failed to write plugin hotkeys to {}", self.path.display())
        })?;
        Ok(())
    }
}

fn default_bindings() -> Vec<PluginHotkeyBinding> {
    vec![
        PluginHotkeyBinding {
            plugin_id: "clipboard".to_string(),
            label: "Clipboard History".to_string(),
            trigger: "cb ".to_string(),
            shortcut: default_clipboard_shortcut().to_string(),
            enabled: true,
        },
        PluginHotkeyBinding {
            plugin_id: "snippets".to_string(),
            label: "Snippets".to_string(),
            trigger: "snip ".to_string(),
            shortcut: "Alt+Cmd+S".to_string(),
            enabled: false,
        },
        PluginHotkeyBinding {
            plugin_id: "ai".to_string(),
            label: "AI Chat".to_string(),
            trigger: "gpt ".to_string(),
            shortcut: "Alt+Cmd+G".to_string(),
            enabled: false,
        },
    ]
}

fn default_clipboard_shortcut() -> &'static str {
    if cfg!(target_os = "macos") {
        "Alt+Cmd+V"
    } else {
        "Ctrl+Shift+V"
    }
}

fn sanitize_bindings(bindings: Vec<PluginHotkeyBinding>) -> Vec<PluginHotkeyBinding> {
    let mut kept: Vec<PluginHotkeyBinding> = Vec::with_capacity(bindings.len());
    for binding in bindings {
        let plugin_id = binding.plugin_id.trim().to_string();
        if plugin_id.is_empty() {
            continue;
        }
        let normalized = normalize_binding(binding, &plugin_id);
        if let Some(existing) = kept
            .iter_mut()
            .find(|candidate| candidate.plugin_id == plugin_id)
        {
            *existing = normalized;
        } else {
            kept.push(normalized);
        }
    }
    kept
}

fn normalize_binding(binding: PluginHotkeyBinding, plugin_id: &str) -> PluginHotkeyBinding {
    let trigger = if binding.trigger.trim().is_empty() {
        format!("{plugin_id} ")
    } else {
        format!("{} ", binding.trigger.trim())
    };
    let label = if binding.label.trim().is_empty() {
        plugin_id.to_string()
    } else {
        binding.label.trim().to_string()
    };
    PluginHotkeyBinding {
        plugin_id: plugin_id.to_string(),
        label,
        trigger,
        shortcut: binding.shortcut.trim().to_string(),
        enabled: binding.enabled,
    }
}

#[cfg(test)]
mod tests {
    use super::{HOTKEY_FILE, PluginHotkeyStore, default_clipboard_shortcut};

    #[test]
    fn hotkey_store_seeds_persists_and_resolves_triggers() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut store = PluginHotkeyStore::load_or_default(dir.path());
        assert!(!dir.path().join(HOTKEY_FILE).exists());

        let clipboard = store
            .bindings()
            .iter()
            .find(|binding| binding.plugin_id == "clipboard")
            .expect("clipboard preset");
        assert_eq!(clipboard.trigger, "cb ");
        assert_eq!(clipboard.shortcut, default_clipboard_shortcut());
        assert!(clipboard.enabled);
        assert_eq!(clipboard.label, "Clipboard History");

        let snippets = store
            .bindings()
            .iter()
            .find(|binding| binding.plugin_id == "snippets")
            .expect("snippets preset");
        assert_eq!(snippets.shortcut, "Alt+Cmd+S");
        assert_eq!(snippets.trigger, "snip ");
        assert!(!snippets.enabled);

        let ai = store
            .bindings()
            .iter()
            .find(|binding| binding.plugin_id == "ai")
            .expect("ai preset");
        assert_eq!(ai.shortcut, "Alt+Cmd+G");
        assert!(!ai.enabled);

        assert_eq!(store.enabled_bindings().len(), 1);
        assert_eq!(store.enabled_bindings()[0].plugin_id, "clipboard");
        assert_eq!(store.trigger_for_hotkey_id("plugin:clipboard"), Some("cb "));
        assert_eq!(
            store.trigger_for_hotkey_id("plugin:snippets"),
            Some("snip ")
        );
        assert_eq!(store.trigger_for_hotkey_id("plugin:ai"), Some("gpt "));
        assert_eq!(store.trigger_for_hotkey_id("clipboard"), None);
        assert_eq!(store.trigger_for_hotkey_id("plugin:"), None);
        assert_eq!(store.trigger_for_hotkey_id("plugin:missing"), None);

        store
            .set_binding("clipboard", "Ctrl+Alt+V", false)
            .expect("update clipboard");
        store
            .set_binding("github", "Alt+Cmd+H", true)
            .expect("insert github");
        assert!(store.set_binding("  ", "Alt+Cmd+X", true).is_err());
        assert!(store.set_binding("github", "   ", true).is_err());

        let reloaded = PluginHotkeyStore::load_or_default(dir.path());
        let clipboard = reloaded
            .bindings()
            .iter()
            .find(|binding| binding.plugin_id == "clipboard")
            .expect("persisted clipboard");
        assert_eq!(clipboard.shortcut, "Ctrl+Alt+V");
        assert!(!clipboard.enabled);
        let github = reloaded
            .bindings()
            .iter()
            .find(|binding| binding.plugin_id == "github")
            .expect("persisted github");
        assert_eq!(github.trigger, "github ");
        assert!(github.enabled);
        assert_eq!(
            reloaded.trigger_for_hotkey_id("plugin:github"),
            Some("github ")
        );
        assert!(
            reloaded
                .enabled_bindings()
                .iter()
                .any(|binding| binding.plugin_id == "github")
        );
        assert!(
            !reloaded
                .enabled_bindings()
                .iter()
                .any(|binding| binding.plugin_id == "clipboard")
        );
    }

    #[test]
    fn corrupt_hotkey_file_falls_back_to_defaults() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(dir.path().join(HOTKEY_FILE), "{not json").expect("write");
        let store = PluginHotkeyStore::load_or_default(dir.path());
        assert_eq!(store.bindings().len(), 3);
        assert_eq!(store.trigger_for_hotkey_id("plugin:clipboard"), Some("cb "));
    }
}
