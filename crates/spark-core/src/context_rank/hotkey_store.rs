use std::path::{Path, PathBuf};

use anyhow::{Context, bail};
use serde::{Deserialize, Serialize};

use crate::stores::io::{
    MAX_STORE_FILE_BYTES, StoreFileRead, backup_corrupt_file, read_store_file, write_atomic,
};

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
    /// Loads bindings from disk with bounded size and symlink rejection, or seeds
    /// clipboard / snippets / AI presets.
    ///
    /// Clipboard is enabled (`Alt+Cmd+V` on macOS, `Ctrl+Shift+V` on Windows & Linux).
    /// Snippets (`Alt+Cmd+S` on macOS, `Ctrl+Alt+S` elsewhere) and AI (`Alt+Cmd+G` on
    /// macOS, `Ctrl+Alt+G` elsewhere) are seeded disabled.
    pub fn load_or_default(config_dir: &Path) -> Self {
        let path = config_dir.join(HOTKEY_FILE);
        let bindings = match read_store_file(&path, MAX_STORE_FILE_BYTES) {
            StoreFileRead::Bytes(bytes) => {
                match serde_json::from_slice::<Vec<PluginHotkeyBinding>>(&bytes) {
                    Ok(raw_bindings) => {
                        let sanitized = sanitize_bindings(raw_bindings);
                        if sanitized.is_empty() {
                            default_bindings_for(cfg!(target_os = "macos"))
                        } else {
                            sanitized
                        }
                    }
                    Err(_) => {
                        backup_corrupt_file(&path, Some(&bytes));
                        default_bindings_for(cfg!(target_os = "macos"))
                    }
                }
            }
            StoreFileRead::Missing
            | StoreFileRead::CorruptOrOversized
            | StoreFileRead::Symlink
            | StoreFileRead::IoError => default_bindings_for(cfg!(target_os = "macos")),
        };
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
        if plugin_id.is_empty() || plugin_id.chars().any(char::is_control) {
            bail!("plugin_id must not be empty or contain control characters");
        }
        if shortcut.is_empty() || shortcut.chars().any(char::is_control) {
            bail!("shortcut must not be empty or contain control characters");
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
        let mut payload = serde_json::to_string_pretty(&self.bindings)
            .context("failed to serialize plugin hotkeys")?;
        payload.push('\n');
        write_atomic(&self.path, payload.as_bytes())
            .with_context(|| format!("failed to write plugin hotkeys to {}", self.path.display()))
    }
}

fn default_bindings_for(is_macos: bool) -> Vec<PluginHotkeyBinding> {
    vec![
        PluginHotkeyBinding {
            plugin_id: "clipboard".to_string(),
            label: "Clipboard History".to_string(),
            trigger: "cb ".to_string(),
            shortcut: default_clipboard_shortcut_for(is_macos).to_string(),
            enabled: true,
        },
        PluginHotkeyBinding {
            plugin_id: "snippets".to_string(),
            label: "Snippets".to_string(),
            trigger: "snip ".to_string(),
            shortcut: default_snippets_shortcut_for(is_macos).to_string(),
            enabled: false,
        },
        PluginHotkeyBinding {
            plugin_id: "ai".to_string(),
            label: "AI Chat".to_string(),
            trigger: "gpt ".to_string(),
            shortcut: default_ai_shortcut_for(is_macos).to_string(),
            enabled: false,
        },
    ]
}

const fn default_clipboard_shortcut_for(is_macos: bool) -> &'static str {
    if is_macos {
        "Alt+Cmd+V"
    } else {
        "Ctrl+Shift+V"
    }
}

const fn default_snippets_shortcut_for(is_macos: bool) -> &'static str {
    if is_macos { "Alt+Cmd+S" } else { "Ctrl+Alt+S" }
}

const fn default_ai_shortcut_for(is_macos: bool) -> &'static str {
    if is_macos { "Alt+Cmd+G" } else { "Ctrl+Alt+G" }
}

fn sanitize_bindings(bindings: Vec<PluginHotkeyBinding>) -> Vec<PluginHotkeyBinding> {
    let mut kept: Vec<PluginHotkeyBinding> = Vec::with_capacity(bindings.len());
    for binding in bindings {
        let plugin_id = binding.plugin_id.trim().to_string();
        if plugin_id.is_empty() || plugin_id.chars().any(char::is_control) {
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
    use super::{HOTKEY_FILE, PluginHotkeyStore, default_bindings_for};

    #[test]
    fn hotkey_store_seeds_persists_and_resolves_triggers() {
        let (want_cb, want_snip, want_ai) = if cfg!(target_os = "macos") {
            ("Alt+Cmd+V", "Alt+Cmd+S", "Alt+Cmd+G")
        } else {
            ("Ctrl+Shift+V", "Ctrl+Alt+S", "Ctrl+Alt+G")
        };
        let dir = tempfile::tempdir().expect("tempdir");
        let mut store = PluginHotkeyStore::load_or_default(dir.path());
        assert!(!dir.path().join(HOTKEY_FILE).exists());

        let clipboard = store
            .bindings()
            .iter()
            .find(|binding| binding.plugin_id == "clipboard")
            .expect("clipboard preset");
        assert_eq!(clipboard.trigger, "cb ");
        assert_eq!(clipboard.shortcut, want_cb);
        assert!(clipboard.enabled);
        assert_eq!(clipboard.label, "Clipboard History");

        let snippets = store
            .bindings()
            .iter()
            .find(|binding| binding.plugin_id == "snippets")
            .expect("snippets preset");
        assert_eq!(snippets.shortcut, want_snip);
        assert_eq!(snippets.trigger, "snip ");
        assert!(!snippets.enabled);

        let ai = store
            .bindings()
            .iter()
            .find(|binding| binding.plugin_id == "ai")
            .expect("ai preset");
        assert_eq!(ai.shortcut, want_ai);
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
            .set_binding("github", "Ctrl+Alt+H", true)
            .expect("insert github");
        let id_err = store.set_binding("  ", "Ctrl+Alt+X", true).unwrap_err();
        assert!(id_err.to_string().contains("plugin_id must not be empty"));
        let sc_err = store.set_binding("github", "   ", true).unwrap_err();
        assert!(sc_err.to_string().contains("shortcut must not be empty"));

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
    fn default_bindings_use_macos_cmd_on_macos_and_ctrl_alt_on_windows_and_linux() {
        let mac = default_bindings_for(true);
        assert_eq!(mac[0].shortcut, "Alt+Cmd+V");
        assert_eq!(mac[1].shortcut, "Alt+Cmd+S");
        assert_eq!(mac[2].shortcut, "Alt+Cmd+G");

        let non_mac = default_bindings_for(false);
        assert_eq!(non_mac[0].shortcut, "Ctrl+Shift+V");
        assert_eq!(non_mac[1].shortcut, "Ctrl+Alt+S");
        assert_eq!(non_mac[2].shortcut, "Ctrl+Alt+G");
        assert!(non_mac.iter().all(|b| !b.shortcut.contains("Cmd")));
    }

    #[test]
    fn corrupt_or_empty_file_falls_back_sanitizes_duplicates_and_rejects_symlinks() {
        let dir = tempfile::tempdir().expect("tempdir");
        for payload in [
            "{not json",
            "[]",
            r#"[{"plugin_id":"  ","label":"x","trigger":"x","shortcut":"Alt+X","enabled":true}]"#,
        ] {
            std::fs::write(dir.path().join(HOTKEY_FILE), payload).expect("write");
            let store = PluginHotkeyStore::load_or_default(dir.path());
            assert_eq!(store.bindings().len(), 3);
            assert_eq!(store.trigger_for_hotkey_id("plugin:clipboard"), Some("cb "));
        }
        assert!(dir.path().join("plugin_hotkeys.json.corrupt").exists());

        let dirty = r#"[
            {"plugin_id":"  ","label":"","trigger":"","shortcut":"Alt+1","enabled":true},
            {"plugin_id":" custom ","label":"  ","trigger":"  ","shortcut":" Alt+1 ","enabled":false},
            {"plugin_id":"custom","label":" Custom Tool ","trigger":" ct ","shortcut":" Ctrl+Alt+C ","enabled":true}
        ]"#;
        std::fs::write(dir.path().join(HOTKEY_FILE), dirty).expect("write dirty");
        let store = PluginHotkeyStore::load_or_default(dir.path());
        assert_eq!(store.bindings().len(), 1);
        let row = &store.bindings()[0];
        assert_eq!(row.plugin_id, "custom");
        assert_eq!(row.label, "Custom Tool");
        assert_eq!(row.trigger, "ct ");
        assert_eq!(row.shortcut, "Ctrl+Alt+C");
        assert!(row.enabled);

        #[cfg(unix)]
        {
            let outside = dir.path().join("outside_hotkeys.json");
            std::fs::write(&outside, b"keep-intact").expect("outside");
            let sym_dir = dir.path().join("sym_cfg");
            std::fs::create_dir_all(&sym_dir).expect("sym_cfg");
            std::os::unix::fs::symlink(&outside, sym_dir.join(HOTKEY_FILE)).expect("symlink");
            let mut sym_store = PluginHotkeyStore::load_or_default(&sym_dir);
            let err = sym_store
                .set_binding("clipboard", "Ctrl+Alt+V", true)
                .unwrap_err();
            let full_err = format!("{err:#}");
            assert!(full_err.contains("symlink"), "{full_err}");
            assert_eq!(std::fs::read(&outside).expect("outside"), b"keep-intact");
        }
    }
}
