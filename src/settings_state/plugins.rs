use super::super::*;
pub(crate) fn map_browser_sources(
    sources: Vec<crate::runtime_bridge::BrowserSourceCard>,
) -> Vec<BrowserSourceDisplay> {
    sources
        .into_iter()
        .map(|source| BrowserSourceDisplay {
            id: source.id,
            name: source.name,
            enabled: source.enabled,
        })
        .collect()
}

pub(crate) fn map_plugins(plugins: Vec<crate::runtime_bridge::PluginCard>) -> Vec<PluginDisplay> {
    plugins
        .into_iter()
        .map(|plugin| PluginDisplay {
            id: plugin.id,
            name: plugin.name,
            trigger: plugin.trigger,
            description: plugin.description,
            domains: plugin.domains,
            permissions: plugin.permissions,
            category: plugin.category,
            enabled: plugin.enabled,
        })
        .collect()
}

pub(crate) fn map_hotkeys(
    hotkeys: Vec<crate::runtime_bridge::PluginHotkeyCard>,
) -> Vec<PluginHotkeyDisplay> {
    hotkeys
        .into_iter()
        .map(|binding| PluginHotkeyDisplay {
            plugin_id: binding.plugin_id,
            label: binding.label,
            trigger: binding.trigger,
            shortcut: binding.shortcut,
            enabled: binding.enabled,
        })
        .collect()
}

impl State {
    pub(crate) fn do_toggle_plugin(&mut self, plugin_id: String) {
        let next_enabled = self
            .plugins
            .iter()
            .find(|plugin| plugin.id == plugin_id)
            .map(|plugin| !plugin.enabled)
            .unwrap_or(true);
        match crate::runtime_bridge::toggle_plugin(&plugin_id, next_enabled) {
            Ok(cards) => {
                self.plugins = map_plugins(cards);
                self.plugin_count = self.plugins.len();
                self.status_toast = if next_enabled {
                    format!("Enabled {plugin_id}")
                } else {
                    format!("Disabled {plugin_id}")
                };
            }
            Err(err) => self.status_toast = format!("Could not update plugin: {err}"),
        }
    }
    pub(crate) fn do_toggle_plugin_hotkey(&mut self, plugin_id: String) {
        let next_enabled = self
            .plugin_hotkeys
            .iter()
            .find(|binding| binding.plugin_id == plugin_id)
            .map(|binding| !binding.enabled)
            .unwrap_or(true);
        match crate::runtime_bridge::toggle_plugin_hotkey(&plugin_id, next_enabled) {
            Ok(cards) => {
                self.plugin_hotkeys = map_hotkeys(cards);
                self.status_toast = if next_enabled {
                    format!("Enabled {plugin_id} hotkey (restart to bind)")
                } else {
                    format!("Disabled {plugin_id} hotkey")
                };
            }
            Err(err) => self.status_toast = format!("Could not update hotkey: {err}"),
        }
    }
    pub(crate) fn do_toggle_browser_source(&mut self, source_id: String) {
        let next_enabled = self
            .browser_sources
            .iter()
            .find(|source| source.id == source_id)
            .map(|source| !source.enabled)
            .unwrap_or(true);
        match crate::runtime_bridge::toggle_browser_source(&source_id, next_enabled) {
            Ok(cards) => {
                self.browser_sources = map_browser_sources(cards);
                self.status_toast = if next_enabled {
                    format!("Enabled {source_id}")
                } else {
                    format!("Disabled {source_id}")
                };
            }
            Err(err) => self.status_toast = format!("Could not update browser source: {err}"),
        }
    }
    pub(crate) fn do_set_github_token_draft(&mut self, value: String) {
        self.github_token_draft = value;
    }
    pub(crate) fn do_save_github_token(&mut self, token: String) {
        let candidate = if token.trim().is_empty() {
            self.github_token_draft.trim().to_string()
        } else {
            token.trim().to_string()
        };
        if candidate.is_empty() {
            self.status_toast = "GitHub token is empty".to_string();
            return;
        }
        match crate::runtime_bridge::save_github_token(&candidate) {
            Ok(()) => {
                self.github_token_saved = true;
                self.github_token_draft.clear();
                self.status_toast = "GitHub token saved in Keychain".to_string();
            }
            Err(err) => self.status_toast = format!("Could not save token: {err}"),
        }
    }
    pub(crate) fn do_clear_github_token(&mut self) {
        match crate::runtime_bridge::clear_github_token() {
            Ok(()) => {
                self.github_token_saved = false;
                self.github_token_draft.clear();
                self.status_toast = "GitHub token cleared".to_string();
            }
            Err(err) => self.status_toast = format!("Could not clear token: {err}"),
        }
    }
}
