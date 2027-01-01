//! Unified plugin registry combining core toggles, built-in OS/CLI plugins, and WASM plugins.
//!
//! Every capability can be turned on or off independently and persists in `<config_dir>/plugins_state.json`.
//! Disabled plugins are omitted from trigger discovery and never execute I/O or Wasm code.

use std::collections::{BTreeMap, HashSet};
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard};

use anyhow::Context;
use spark_core::{
    ActiveContext, AsyncClose, AsyncPluginProvider, PluginActionOutcome, PluginTriggerMeta,
    QueryContext, SearchItem, SparkEngine,
};
use spark_plugin_host::{PluginManifest, WasmPluginHost};
use spark_plugins_builtin::{
    ActiveBrowserTab, BrowserSourceCard, BuiltinPluginRegistry, QuicklinkEntry, SnippetEntry,
    SnippetImportReport, SnippetImportSource,
};
use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;

const STATE_FILE: &str = "plugins_state.json";

#[derive(Debug, Clone)]
pub struct PluginCard {
    pub id: String,
    pub name: String,
    pub trigger: String,
    pub description: String,
    pub domains: String,
    /// Host permission badges, or `"Built-in"` for a native plugin.
    pub permissions: String,
    pub category: String,
    pub enabled: bool,
}

struct CoreCapability {
    id: &'static str,
    name: &'static str,
    trigger: &'static str,
    description: &'static str,
}

const CORE_CAPABILITIES: &[CoreCapability] = &[
    CoreCapability {
        id: "web-search",
        name: "Web Search",
        trigger: "gg / ddg",
        description: "Instant Google, DuckDuckGo, GitHub, Wikipedia, and YouTube web triggers",
    },
    CoreCapability {
        id: "calculator",
        name: "Calculator & Units",
        trigger: "=",
        description: "Inline math, currency, unit conversions, and programmer bases via Numbat",
    },
    CoreCapability {
        id: "clipboard",
        name: "Clipboard History",
        trigger: "cb",
        description: "Searchable local SQLite clipboard history with password-manager exclusion",
    },
    CoreCapability {
        id: "files",
        name: "File Search",
        trigger: "f / ~",
        description: "Spotlight and filesystem search with live directory browsing",
    },
];

pub struct PluginHub {
    config_dir: PathBuf,
    builtins: Mutex<Arc<BuiltinPluginRegistry>>,
    pub(in crate::plugin_hub) wasm: Option<Arc<WasmPluginHost>>,
    core_and_wasm_state: Mutex<BTreeMap<String, bool>>,
    #[cfg(test)]
    active_context: Mutex<(Option<PathBuf>, Vec<PathBuf>)>,
}

impl PluginHub {
    pub fn new(config_dir: PathBuf, wasm: Option<Arc<WasmPluginHost>>) -> Self {
        if let Some(host) = &wasm {
            host.set_config_dir(config_dir.clone());
        }
        let builtins = Arc::new(BuiltinPluginRegistry::new(config_dir.clone()));
        let core_and_wasm = load_core_and_wasm_state(&config_dir, wasm.as_ref());

        Self {
            config_dir,
            builtins: Mutex::new(builtins),
            wasm,
            core_and_wasm_state: Mutex::new(core_and_wasm),
            #[cfg(test)]
            active_context: Mutex::new((None, Vec::new())),
        }
    }

    pub fn apply_core_states(&self, engine: &SparkEngine) {
        let state = lock(&self.core_and_wasm_state);
        for cap in CORE_CAPABILITIES {
            let enabled = state.get(cap.id).copied().unwrap_or(true);
            engine.set_core_plugin_enabled(cap.id, enabled);
        }
    }

    /// Re-read plugin toggles, browser sources, and built-in enablement after a config pull.
    pub fn reload_from_disk(&self, engine: &SparkEngine) {
        let core_and_wasm = load_core_and_wasm_state(&self.config_dir, self.wasm.as_ref());
        *lock(&self.core_and_wasm_state) = core_and_wasm;
        self.apply_core_states(engine);
        *lock(&self.builtins) = Arc::new(BuiltinPluginRegistry::new(self.config_dir.clone()));
    }

    pub(in crate::plugin_hub) fn builtin_plugins(&self) -> Arc<BuiltinPluginRegistry> {
        Arc::clone(&lock(&self.builtins))
    }

    pub fn wasm_host(&self) -> Option<&Arc<WasmPluginHost>> {
        self.wasm.as_ref()
    }

    /// Preview providers from enabled WASM plugins plus the built-in defaults.
    pub fn preview_registry(&self) -> spark_core::PreviewRegistry {
        match &self.wasm {
            Some(host) => host.build_preview_registry(),
            None => spark_core::PreviewRegistry::with_builtin_defaults(),
        }
    }

    pub fn is_core_enabled(&self, id: &str) -> bool {
        lock(&self.core_and_wasm_state)
            .get(id)
            .copied()
            .unwrap_or(true)
    }

    pub fn set_enabled(
        &self,
        id: &str,
        enabled: bool,
        engine: Option<&SparkEngine>,
    ) -> anyhow::Result<()> {
        if CORE_CAPABILITIES.iter().any(|cap| cap.id == id) {
            {
                let mut state = lock(&self.core_and_wasm_state);
                state.insert(id.to_string(), enabled);
                persist_state_entry(&self.config_dir.join(STATE_FILE), id, enabled)?;
            }
            if let Some(engine) = engine {
                engine.set_core_plugin_enabled(id, enabled);
            }
            return Ok(());
        }

        if self.owns_live_builtin(id) {
            return self.builtin_plugins().set_enabled(id, enabled);
        }

        if let Some(host) = &self.wasm
            && host
                .loaded_manifests()
                .iter()
                .any(|manifest| manifest.id == id)
        {
            {
                let mut state = lock(&self.core_and_wasm_state);
                state.insert(id.to_string(), enabled);
                persist_state_entry(&self.config_dir.join(STATE_FILE), id, enabled)?;
            }
            host.set_enabled(id, enabled);
            return Ok(());
        }

        anyhow::bail!("unknown plugin `{id}`")
    }

    pub fn list_cards(&self) -> Vec<PluginCard> {
        let mut cards = Vec::new();
        let state = lock(&self.core_and_wasm_state).clone();

        for cap in CORE_CAPABILITIES {
            cards.push(PluginCard {
                id: cap.id.to_string(),
                name: cap.name.to_string(),
                trigger: cap.trigger.to_string(),
                description: cap.description.to_string(),
                domains: "local".to_string(),
                permissions: String::new(),
                category: "core".to_string(),
                enabled: state.get(cap.id).copied().unwrap_or(true),
            });
        }

        let shadowed = self.wasm_backed_ids();
        let builtin_ids: HashSet<String> = self
            .builtin_plugins()
            .list_plugins()
            .iter()
            .map(|plugin| plugin.id.to_ascii_lowercase())
            .collect();
        if let Some(host) = &self.wasm {
            for manifest in host.loaded_manifests() {
                let id = manifest.id.to_ascii_lowercase();
                if builtin_ids.contains(&id) && !shadowed.contains(&id) {
                    continue;
                }
                let enabled = state
                    .get(&manifest.id)
                    .copied()
                    .unwrap_or_else(|| host.is_enabled(&manifest.id));
                cards.push(wasm_card(&manifest, enabled));
            }
        }

        for builtin in self.builtin_plugins().list_plugins() {
            if shadowed.contains(&builtin.id.to_ascii_lowercase()) {
                continue;
            }
            cards.push(PluginCard {
                id: builtin.id,
                name: builtin.name,
                trigger: builtin.trigger,
                description: builtin.description,
                domains: "local / cli".to_string(),
                permissions: "Built-in".to_string(),
                category: builtin.category,
                enabled: builtin.enabled,
            });
        }

        cards
    }

    pub fn list_browser_sources(&self) -> Vec<BrowserSourceCard> {
        self.builtin_plugins().list_browser_sources()
    }

    pub fn set_browser_source_enabled(
        &self,
        id: &str,
        enabled: bool,
    ) -> anyhow::Result<Vec<BrowserSourceCard>> {
        self.builtin_plugins()
            .set_browser_source_enabled(id, enabled)
    }

    /// Remember the directory Live Grep (`rg`) should search. `None` clears the override.
    pub fn set_grep_root(&self, root: Option<PathBuf>) {
        self.builtin_plugins().set_grep_root(root);
    }

    /// Push the frontmost directory and selection into grep, hash, archive, and WASM plugins.
    pub fn set_active_context(&self, active_dir: Option<PathBuf>, selected_files: Vec<PathBuf>) {
        if let Some(dir) = active_dir.clone() {
            self.set_grep_root(Some(dir));
        }
        #[cfg(test)]
        {
            *lock(&self.active_context) = (active_dir.clone(), selected_files.clone());
        }
        self.builtin_plugins()
            .set_active_context(active_dir.clone(), selected_files.clone());
        if let Some(host) = &self.wasm {
            host.set_active_context(wasm_active_context(active_dir, selected_files));
        }
    }

    #[cfg(test)]
    pub(crate) fn active_context_for_test(&self) -> (Option<PathBuf>, Vec<PathBuf>) {
        lock(&self.active_context).clone()
    }

    /// The Live Grep root, or the working directory / home directory when unset.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn grep_root(&self) -> PathBuf {
        self.builtin_plugins().grep_root()
    }

    pub fn snippets_file_path(&self) -> PathBuf {
        self.builtin_plugins().snippets_file_path()
    }

    pub fn list_snippets(&self) -> Vec<SnippetEntry> {
        self.builtin_plugins().list_snippets()
    }

    pub fn get_snippet(&self, id: &str) -> Option<SnippetEntry> {
        self.builtin_plugins().get_snippet(id)
    }

    pub fn upsert_snippet(
        &self,
        id: Option<String>,
        name: String,
        keywords: Vec<String>,
        body: String,
    ) -> anyhow::Result<Vec<SnippetEntry>> {
        self.builtin_plugins()
            .upsert_snippet(id, name, keywords, body)
    }

    pub fn delete_snippet(&self, id: &str) -> anyhow::Result<Vec<SnippetEntry>> {
        self.builtin_plugins().delete_snippet(id)
    }

    /// Fan the frontmost browser and its active tab into tab, QR, clip, and vault plugins.
    pub fn set_active_browser_context(
        &self,
        bundle_id: Option<String>,
        active_tab: Option<ActiveBrowserTab>,
    ) {
        if let Some(host) = &self.wasm {
            host.set_active_browser_tab(active_tab.as_ref().map(wasm_browser_tab));
        }
        self.builtin_plugins()
            .set_active_browser_context(bundle_id, active_tab);
    }

    /// VS Code, Cursor, Windsurf, and Neovim snippet directories.
    pub fn discover_vscode_snippet_sources(&self) -> Vec<SnippetImportSource> {
        self.builtin_plugins().discover_vscode_snippet_sources()
    }

    /// Import a VS Code-compatible snippet file or directory into Spark.
    pub fn import_vscode_snippets(&self, path: &Path) -> anyhow::Result<SnippetImportReport> {
        self.builtin_plugins().import_vscode_snippets(path)
    }

    pub fn quicklinks_file_path(&self) -> PathBuf {
        self.builtin_plugins().quicklinks_file_path()
    }

    pub fn list_quicklinks(&self) -> Vec<QuicklinkEntry> {
        self.builtin_plugins().list_quicklinks()
    }

    pub fn upsert_quicklink(
        &self,
        id: Option<String>,
        name: String,
        keyword: String,
        url_template: String,
    ) -> anyhow::Result<Vec<QuicklinkEntry>> {
        self.builtin_plugins()
            .upsert_quicklink(id, name, keyword, url_template)
    }

    pub fn delete_quicklink(&self, id: &str) -> anyhow::Result<Vec<QuicklinkEntry>> {
        self.builtin_plugins().delete_quicklink(id)
    }

    pub fn set_menu_bar_target(&self, pid: Option<i32>, app_name: Option<String>) {
        self.builtin_plugins().set_menu_bar_target(pid, app_name);
    }

    pub fn set_window_manager_target(&self, pid: Option<i32>) {
        self.builtin_plugins().set_window_manager_target(pid);
    }

    pub(in crate::plugin_hub) fn owns_builtin(&self, plugin_id: &str) -> bool {
        self.owns_live_builtin(plugin_id)
    }

    pub(in crate::plugin_hub) fn wasm_backed_ids(&self) -> HashSet<String> {
        wasm_backed_ids(self.wasm.as_ref(), &self.config_dir)
    }

    fn owns_live_builtin(&self, plugin_id: &str) -> bool {
        let key = plugin_id.trim().to_ascii_lowercase();
        if self.wasm_backed_ids().contains(&key) {
            return false;
        }
        self.builtin_plugins()
            .list_plugins()
            .iter()
            .any(|plugin| plugin.id.eq_ignore_ascii_case(plugin_id))
    }
}

mod provider;
mod state;

use state::{
    load_core_and_wasm_state, lock, persist_state_entry, wasm_active_context, wasm_backed_ids,
    wasm_browser_tab, wasm_card,
};

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_host;
