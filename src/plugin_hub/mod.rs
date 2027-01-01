//! Unified plugin registry combining core toggles and WASM plugins.
//!
//! Every capability can be turned on or off independently and persists in `<config_dir>/plugins_state.json`.
//! Disabled plugins are omitted from trigger discovery and never execute Wasm code.

use std::collections::BTreeMap;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard};

use anyhow::Context;
use spark_cap_browser::{ActiveBrowserTab, BrowserSourceCard, BrowserSourceStore};
use spark_core::{
    ActiveContext, AsyncClose, AsyncPluginProvider, PluginActionOutcome, PluginTriggerMeta,
    QueryContext, QuicklinkEntry, QuicklinkStore, SearchItem, SnippetEntry, SnippetImportReport,
    SnippetImportSource, SnippetStore, SparkEngine,
};
use spark_plugin_host::{PluginManifest, WasmPluginHost};
use tokio_util::sync::CancellationToken;

const STATE_FILE: &str = "plugins_state.json";

#[derive(Debug, Clone)]
pub struct PluginCard {
    pub id: String,
    pub name: String,
    pub trigger: String,
    pub description: String,
    pub domains: String,
    /// Host permission badges, or an empty string for a core capability.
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

type TriggerCachePair = (Arc<Vec<PluginTriggerMeta>>, Arc<Vec<PluginTriggerMeta>>);

pub struct PluginHub {
    config_dir: PathBuf,
    browser_sources: Mutex<BrowserSourceStore>,
    snippets: SnippetStore,
    quicklinks: QuicklinkStore,
    pub(in crate::plugin_hub) wasm: Option<Arc<WasmPluginHost>>,
    pub(in crate::plugin_hub) triggers_cache: Mutex<Option<TriggerCachePair>>,
    core_and_wasm_state: Mutex<BTreeMap<String, bool>>,
    active_context: Mutex<ActiveContext>,
    #[cfg(test)]
    browser_context: Mutex<(Option<String>, Option<ActiveBrowserTab>)>,
}

impl PluginHub {
    pub fn new(config_dir: PathBuf, wasm: Option<Arc<WasmPluginHost>>) -> Self {
        if let Some(host) = &wasm {
            host.set_config_dir(config_dir.clone());
        }
        let core_and_wasm = load_core_and_wasm_state(&config_dir, wasm.as_ref());
        let initial_context = seed_fixture_context(wasm.as_ref());
        Self {
            browser_sources: Mutex::new(BrowserSourceStore::new(&config_dir)),
            snippets: SnippetStore::new(&config_dir),
            quicklinks: QuicklinkStore::new(&config_dir),
            config_dir,
            wasm,
            triggers_cache: Mutex::new(None),
            core_and_wasm_state: Mutex::new(core_and_wasm),
            active_context: Mutex::new(initial_context),
            #[cfg(test)]
            browser_context: Mutex::new((None, None)),
        }
    }

    pub fn apply_core_states(&self, engine: &SparkEngine) {
        let state = lock(&self.core_and_wasm_state);
        for cap in CORE_CAPABILITIES {
            let enabled = state.get(cap.id).copied().unwrap_or(true);
            engine.set_core_plugin_enabled(cap.id, enabled);
        }
    }

    /// Re-read plugin toggles and browser sources after a config pull.
    pub fn reload_from_disk(&self, engine: &SparkEngine) {
        let core_and_wasm = load_core_and_wasm_state(&self.config_dir, self.wasm.as_ref());
        *lock(&self.core_and_wasm_state) = core_and_wasm;
        self.apply_core_states(engine);
        *lock(&self.browser_sources) = BrowserSourceStore::new(&self.config_dir);
    }

    pub fn wasm_host(&self) -> Option<&Arc<WasmPluginHost>> {
        self.wasm.as_ref()
    }

    /// Cached preview providers from enabled WASM plugins plus the built-in defaults.
    pub fn preview_registry(&self) -> Arc<spark_core::PreviewRegistry> {
        match &self.wasm {
            Some(host) => host.preview_registry(),
            None => Arc::new(spark_core::PreviewRegistry::with_builtin_defaults()),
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
        if let Some(host) = &self.wasm {
            for manifest in host.loaded_manifests() {
                let enabled = state
                    .get(&manifest.id)
                    .copied()
                    .unwrap_or_else(|| host.is_enabled(&manifest.id));
                cards.push(wasm_card(&manifest, enabled));
            }
        }
        cards
    }

    pub fn list_browser_sources(&self) -> Vec<BrowserSourceCard> {
        lock(&self.browser_sources).list()
    }

    pub fn set_browser_source_enabled(
        &self,
        id: &str,
        enabled: bool,
    ) -> anyhow::Result<Vec<BrowserSourceCard>> {
        lock(&self.browser_sources).set_enabled(id, enabled)
    }

    /// Push the frontmost directory and selection into every WASM plugin.
    ///
    /// `source_app`, `source_bundle_id`, and `source_pid` are left unchanged.
    pub fn set_active_context(&self, active_dir: Option<PathBuf>, selected_files: Vec<PathBuf>) {
        let snapshot = {
            let mut ctx = lock(&self.active_context);
            ctx.active_dir = active_dir;
            ctx.selected_files = selected_files;
            ctx.clone()
        };
        if let Some(host) = &self.wasm {
            host.set_active_context(snapshot);
        }
    }

    /// Frontmost app that was active before the launcher opened.
    ///
    /// `None` pid and names clear those fields. The active directory and selection stay put.
    pub fn set_frontmost_target(
        &self,
        pid: Option<i32>,
        app_name: Option<String>,
        bundle_id: Option<String>,
    ) {
        let snapshot = {
            let mut ctx = lock(&self.active_context);
            ctx.source_pid = pid;
            ctx.source_app = app_name.unwrap_or_default();
            ctx.source_bundle_id = bundle_id.unwrap_or_default();
            ctx.clone()
        };
        if let Some(host) = &self.wasm {
            host.set_active_context(snapshot);
        }
    }

    #[cfg(test)]
    pub(crate) fn active_context_for_test(&self) -> ActiveContext {
        lock(&self.active_context).clone()
    }

    pub fn active_dir(&self) -> Option<PathBuf> {
        lock(&self.active_context).active_dir.clone()
    }

    /// The active directory, or the working directory / home directory when unset.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn grep_root(&self) -> PathBuf {
        if let Some(root) = lock(&self.active_context).active_dir.clone() {
            return root;
        }
        if let Ok(cwd) = std::env::current_dir()
            && cwd.is_dir()
        {
            return cwd;
        }
        dirs::home_dir().unwrap_or_else(|| PathBuf::from("."))
    }

    pub fn snippets_file_path(&self) -> PathBuf {
        self.snippets.file_path()
    }

    pub fn list_snippets(&self) -> Vec<SnippetEntry> {
        self.snippets.list()
    }

    pub fn get_snippet(&self, id: &str) -> Option<SnippetEntry> {
        self.snippets.get(id)
    }

    pub fn upsert_snippet(
        &self,
        id: Option<String>,
        name: String,
        keywords: Vec<String>,
        body: String,
    ) -> anyhow::Result<Vec<SnippetEntry>> {
        self.snippets.upsert(id, name, keywords, body)
    }

    pub fn delete_snippet(&self, id: &str) -> anyhow::Result<Vec<SnippetEntry>> {
        self.snippets.delete(id)
    }

    /// Fan the frontmost browser tab into WASM plugins. `None` clears the previous tab.
    pub fn set_active_browser_context(
        &self,
        bundle_id: Option<String>,
        active_tab: Option<ActiveBrowserTab>,
    ) {
        #[cfg(test)]
        {
            *lock(&self.browser_context) = (bundle_id.clone(), active_tab.clone());
        }
        #[cfg(not(test))]
        let _ = bundle_id;
        if let Some(host) = &self.wasm {
            host.set_active_browser_tab(active_tab);
        }
    }

    #[cfg(test)]
    pub(crate) fn browser_context_for_test(&self) -> (Option<String>, Option<ActiveBrowserTab>) {
        lock(&self.browser_context).clone()
    }

    pub fn discover_vscode_snippet_sources(&self) -> Vec<SnippetImportSource> {
        spark_core::discover_vscode_snippet_sources()
    }

    pub fn import_vscode_snippets(&self, path: &Path) -> anyhow::Result<SnippetImportReport> {
        self.snippets.import_vscode(path)
    }

    pub fn quicklinks_file_path(&self) -> PathBuf {
        self.quicklinks.file_path()
    }

    pub fn list_quicklinks(&self) -> Vec<QuicklinkEntry> {
        self.quicklinks.list()
    }

    pub fn upsert_quicklink(
        &self,
        id: Option<String>,
        name: String,
        keyword: String,
        url_template: String,
    ) -> anyhow::Result<Vec<QuicklinkEntry>> {
        self.quicklinks.upsert(id, name, keyword, url_template)
    }

    pub fn delete_quicklink(&self, id: &str) -> anyhow::Result<Vec<QuicklinkEntry>> {
        self.quicklinks.delete(id)
    }
}

mod context;
mod provider;
mod state;
mod surface;
mod surface_match;

use state::{load_core_and_wasm_state, lock, persist_state_entry, seed_fixture_context, wasm_card};
pub use surface::{DrawerActionSpec, RingTool};

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_host;
#[cfg(test)]
mod tests_surface;
