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
    AsyncClose, AsyncPluginProvider, PluginActionOutcome, PluginTriggerMeta, QueryContext,
    SearchItem, SparkEngine,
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
    wasm: Option<Arc<WasmPluginHost>>,
    core_and_wasm_state: Mutex<BTreeMap<String, bool>>,
    #[cfg(test)]
    active_context: Mutex<(Option<PathBuf>, Vec<PathBuf>)>,
}

impl PluginHub {
    pub fn new(config_dir: PathBuf, wasm: Option<Arc<WasmPluginHost>>) -> Self {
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

    fn builtin_plugins(&self) -> Arc<BuiltinPluginRegistry> {
        Arc::clone(&lock(&self.builtins))
    }

    pub fn wasm_host(&self) -> Option<&Arc<WasmPluginHost>> {
        self.wasm.as_ref()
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

        if self
            .builtin_plugins()
            .list_plugins()
            .iter()
            .any(|plugin| plugin.id == id)
        {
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
                cards.push(wasm_card(manifest, enabled));
            }
        }

        for builtin in self.builtin_plugins().list_plugins() {
            cards.push(PluginCard {
                id: builtin.id,
                name: builtin.name,
                trigger: builtin.trigger,
                description: builtin.description,
                domains: "local / cli".to_string(),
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

    /// Push the frontmost directory and selection into grep, hash, and archive.
    pub fn set_active_context(&self, active_dir: Option<PathBuf>, selected_files: Vec<PathBuf>) {
        if let Some(dir) = active_dir.clone() {
            self.set_grep_root(Some(dir));
        }
        #[cfg(test)]
        {
            *lock(&self.active_context) = (active_dir.clone(), selected_files.clone());
        }
        self.builtin_plugins()
            .set_active_context(active_dir, selected_files);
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

    fn owns_builtin(&self, plugin_id: &str) -> bool {
        self.builtin_plugins()
            .list_plugins()
            .iter()
            .any(|plugin| plugin.id.eq_ignore_ascii_case(plugin_id))
    }
}

impl AsyncPluginProvider for PluginHub {
    fn static_triggers(&self) -> Vec<PluginTriggerMeta> {
        let mut triggers = Vec::new();
        let mut seen = HashSet::new();

        if let Some(host) = &self.wasm {
            for meta in host.static_triggers() {
                if seen.insert(meta.trigger.to_ascii_lowercase()) {
                    triggers.push(meta);
                }
            }
        }

        for meta in self.builtin_plugins().static_triggers() {
            if seen.insert(meta.trigger.to_ascii_lowercase()) {
                triggers.push(meta);
            }
        }

        triggers
    }

    fn query<'a>(
        &'a self,
        ctx: QueryContext,
        cancel: CancellationToken,
    ) -> Pin<Box<dyn Future<Output = Vec<SearchItem>> + Send + 'a>> {
        Box::pin(async move {
            if cancel.is_cancelled() {
                return Vec::new();
            }

            let mut tasks = JoinSet::new();
            let builtins = self.builtin_plugins();
            let builtin_ctx = ctx.clone();
            let builtin_cancel = cancel.clone();
            tasks.spawn(async move {
                tokio::select! {
                    biased;
                    _ = builtin_cancel.cancelled() => Vec::new(),
                    items = builtins.query(builtin_ctx, builtin_cancel.clone()) => items,
                }
            });

            if let Some(wasm) = &self.wasm {
                let wasm = Arc::clone(wasm);
                let wasm_ctx = ctx.clone();
                let wasm_cancel = cancel.clone();
                tasks.spawn(async move {
                    tokio::select! {
                        biased;
                        _ = wasm_cancel.cancelled() => Vec::new(),
                        items = wasm.query(wasm_ctx, wasm_cancel.clone()) => items,
                    }
                });
            }

            let mut items = Vec::new();
            loop {
                tokio::select! {
                    biased;
                    _ = cancel.cancelled() => {
                        tasks.abort_all();
                        return Vec::new();
                    }
                    joined = tasks.join_next() => {
                        match joined {
                            Some(Ok(batch)) => items.extend(batch),
                            Some(Err(_)) => {}
                            None => break,
                        }
                    }
                }
            }
            items
        })
    }

    fn execute<'a>(
        &'a self,
        plugin_id: &'a str,
        action_id: &'a str,
        payload: &'a str,
        cancel: CancellationToken,
    ) -> Pin<Box<dyn Future<Output = anyhow::Result<PluginActionOutcome>> + Send + 'a>> {
        let plugin_id = plugin_id.to_string();
        let action_id = action_id.to_string();
        let payload = payload.to_string();
        Box::pin(async move {
            if cancel.is_cancelled() {
                anyhow::bail!("cancelled");
            }
            if self.owns_builtin(&plugin_id) {
                return self
                    .builtin_plugins()
                    .execute(&plugin_id, &action_id, &payload, cancel)
                    .await;
            }
            if let Some(wasm) = &self.wasm {
                return wasm.execute(&plugin_id, &action_id, &payload, cancel).await;
            }
            anyhow::bail!("unknown plugin `{plugin_id}`")
        })
    }
}

impl AsyncClose for PluginHub {
    fn close(&self) -> impl Future<Output = ()> + Send {
        let wasm = self.wasm.clone();
        async move {
            if let Some(host) = wasm {
                host.close().await;
            }
        }
    }
}

fn wasm_card(manifest: PluginManifest, enabled: bool) -> PluginCard {
    let domains = if manifest.permissions.allowed_domains.is_empty() {
        "wasm · offline".to_string()
    } else {
        format!("wasm · {}", manifest.permissions.allowed_domains.join(", "))
    };
    PluginCard {
        id: manifest.id,
        name: manifest.name,
        trigger: manifest.trigger,
        description: manifest.description,
        domains,
        category: "wasm".to_string(),
        enabled,
    }
}

fn load_core_and_wasm_state(
    config_dir: &Path,
    wasm: Option<&Arc<WasmPluginHost>>,
) -> BTreeMap<String, bool> {
    let persisted = read_state_map(&config_dir.join(STATE_FILE));
    let mut core_and_wasm = BTreeMap::new();
    for cap in CORE_CAPABILITIES {
        let enabled = persisted.get(cap.id).copied().unwrap_or(true);
        core_and_wasm.insert(cap.id.to_string(), enabled);
    }
    if let Some(host) = wasm {
        for manifest in host.loaded_manifests() {
            let enabled = persisted.get(&manifest.id).copied().unwrap_or(true);
            core_and_wasm.insert(manifest.id.clone(), enabled);
            host.set_enabled(&manifest.id, enabled);
        }
    }
    core_and_wasm
}

fn read_state_map(path: &Path) -> BTreeMap<String, bool> {
    let Ok(bytes) = std::fs::read(path) else {
        return BTreeMap::new();
    };
    let Ok(value) = serde_json::from_slice::<serde_json::Value>(&bytes) else {
        return BTreeMap::new();
    };
    let Some(map) = value.as_object() else {
        return BTreeMap::new();
    };
    map.iter()
        .filter_map(|(key, val)| val.as_bool().map(|flag| (key.clone(), flag)))
        .collect()
}

fn persist_state_entry(path: &Path, id: &str, enabled: bool) -> anyhow::Result<()> {
    let mut merged: BTreeMap<String, serde_json::Value> = std::fs::read(path)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default();
    merged.insert(id.to_string(), serde_json::Value::Bool(enabled));
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let bytes = serde_json::to_vec_pretty(&merged).context("encode plugin toggles")?;
    let file_name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| STATE_FILE.to_string());
    let tmp = path.with_file_name(format!("{file_name}.tmp"));
    std::fs::write(&tmp, &bytes).with_context(|| format!("write {}", tmp.display()))?;
    if let Err(err) = std::fs::rename(&tmp, path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(err).with_context(|| format!("rename {}", path.display()));
    }
    Ok(())
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().expect("plugin hub mutex poisoned")
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU64, Ordering};

    use super::*;

    struct TestTemp {
        path: PathBuf,
    }

    impl TestTemp {
        fn new(prefix: &str) -> Self {
            static SEQ: AtomicU64 = AtomicU64::new(0);
            let seq = SEQ.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!("{prefix}-{}-{seq}", std::process::id()));
            std::fs::create_dir_all(&path).expect("temp dir");
            Self { path }
        }

        fn path(&self) -> &Path {
            &self.path
        }
    }

    impl std::ops::Deref for TestTemp {
        type Target = Path;

        fn deref(&self) -> &Path {
            &self.path
        }
    }

    impl AsRef<Path> for TestTemp {
        fn as_ref(&self) -> &Path {
            &self.path
        }
    }

    impl Drop for TestTemp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.path);
        }
    }

    #[test]
    fn browser_sources_and_snippets_round_trip() {
        let dir = TestTemp::new("spark-settings-hub");
        let hub = PluginHub::new(dir.to_path_buf(), None);
        let sources = hub.list_browser_sources();
        assert_eq!(sources.len(), 7);
        assert!(sources.iter().all(|source| source.enabled));

        let updated = hub
            .set_browser_source_enabled("edge", false)
            .expect("disable edge");
        assert!(
            updated
                .iter()
                .any(|source| source.id == "edge" && !source.enabled)
        );
        assert!(
            hub.list_browser_sources()
                .iter()
                .any(|source| source.id == "edge" && !source.enabled)
        );
        assert!(
            hub.set_browser_source_enabled("opera", false)
                .unwrap_err()
                .to_string()
                .contains("unknown browser source")
        );

        assert!(hub.snippets_file_path().ends_with("snippets.json"));
        let created = hub
            .upsert_snippet(
                None,
                "Daily Standup".to_string(),
                vec!["standup".to_string(), " daily ".to_string()],
                "Date: {date}".to_string(),
            )
            .expect("create snippet");
        let saved = created
            .iter()
            .find(|snippet| snippet.name == "Daily Standup")
            .expect("new snippet");
        assert!(saved.keywords.iter().any(|keyword| keyword == "standup"));
        assert!(hub.snippets_file_path().is_file());

        let edited = hub
            .upsert_snippet(
                Some(saved.id.clone()),
                "Daily Standup".to_string(),
                vec!["standup".to_string()],
                "Date: {date}\n- Today:".to_string(),
            )
            .expect("edit snippet");
        assert!(
            edited
                .iter()
                .any(|snippet| { snippet.id == saved.id && snippet.body.contains("Today") })
        );

        let deleted = hub.delete_snippet(&saved.id).expect("delete snippet");
        assert!(deleted.iter().all(|snippet| snippet.id != saved.id));
        assert!(
            hub.list_snippets()
                .iter()
                .all(|snippet| snippet.id != saved.id)
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn grep_root_is_forwarded_to_live_grep() {
        let dir = TestTemp::new("spark-hub-grep");
        let hub = PluginHub::new(dir.join("config"), None);
        let root = dir.join("project");
        std::fs::create_dir_all(&root).expect("grep root");
        hub.set_grep_root(Some(root.clone()));
        assert_eq!(hub.grep_root(), root);
        hub.set_grep_root(None);
        assert_ne!(hub.grep_root(), root);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn quicklinks_and_frontmost_targets_are_forwarded() {
        let dir = TestTemp::new("spark-hub-ql");
        let hub = PluginHub::new(dir.join("config"), None);
        assert!(hub.quicklinks_file_path().ends_with("quicklinks.json"));
        let before = hub.list_quicklinks();
        assert!(before.len() >= 3);
        let created = hub
            .upsert_quicklink(
                None,
                "Docs".to_string(),
                "docs".to_string(),
                "https://docs.rs/{query}".to_string(),
            )
            .expect("create quicklink");
        assert_eq!(created.len(), before.len() + 1);
        let saved = created
            .iter()
            .find(|entry| entry.keyword == "docs")
            .expect("new quicklink");
        assert_eq!(hub.list_quicklinks().len(), before.len() + 1);
        let deleted = hub.delete_quicklink(&saved.id).expect("delete");
        assert_eq!(deleted.len(), before.len());
        assert!(deleted.iter().all(|entry| entry.id != saved.id));
        hub.set_menu_bar_target(Some(42), Some("Safari".to_string()));
        hub.set_window_manager_target(Some(42));
        hub.set_menu_bar_target(None, None);
        hub.set_window_manager_target(Some(0));
        hub.set_window_manager_target(None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn active_context_and_snippet_lookup_are_forwarded() {
        let dir = TestTemp::new("spark-hub-context");
        let hub = PluginHub::new(dir.join("config"), None);
        let root = dir.join("project");
        let file = root.join("notes.txt");
        std::fs::create_dir_all(&root).expect("project");
        std::fs::write(&file, b"n").expect("file");
        hub.set_active_context(Some(root.clone()), vec![file.clone()]);
        assert_eq!(hub.grep_root(), root);
        assert_eq!(hub.active_context_for_test(), (Some(root), vec![file]));
        let date = hub.get_snippet("date").expect("default date snippet");
        assert_eq!(date.body, "{date}");
        assert!(hub.get_snippet("missing-snippet").is_none());
        hub.set_active_context(None, Vec::new());
        assert_eq!(hub.active_context_for_test(), (None, Vec::new()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn active_browser_context_and_vscode_imports_are_forwarded() {
        use spark_core::{AsyncPluginProvider, QueryContext};
        use spark_plugins_builtin::ActiveBrowserTab;
        use tokio_util::sync::CancellationToken;

        let dir = TestTemp::new("spark-hub-browser");
        std::fs::create_dir_all(dir.path().join("config")).expect("temp config dir");
        let hub = PluginHub::new(dir.join("config"), None);
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("hub test runtime");
        let clip_query = QueryContext {
            generation: 1,
            raw_query: "clip ".to_string(),
            trigger: Some("clip".to_string()),
            terms: String::new(),
            limit: 8,
        };
        let query = |context: QueryContext| {
            runtime.block_on(async {
                tokio::time::timeout(
                    std::time::Duration::from_secs(5),
                    AsyncPluginProvider::query(&hub, context, CancellationToken::new()),
                )
                .await
                .expect("clip query")
            })
        };
        let before = query(clip_query.clone());
        assert!(
            before.iter().any(|item| item.id == "web-clipper:hint"),
            "empty browser context should ask for a tab"
        );
        assert!(before.iter().all(|item| item.id != "web-clipper:clean-url"));

        let url = "https://example.com/spark-tab";
        hub.set_active_browser_context(
            Some("com.apple.Safari".to_string()),
            Some(ActiveBrowserTab {
                browser_id: "safari".to_string(),
                browser_name: "Safari".to_string(),
                bundle_id: "com.apple.Safari".to_string(),
                title: "Spark Tab".to_string(),
                url: url.to_string(),
            }),
        );
        let active = query(clip_query.clone());
        assert!(
            active
                .iter()
                .any(|item| { item.id == "web-clipper:clean-url" && item.subtitle == url }),
            "active tab should be forwarded to the clipper"
        );

        hub.set_active_browser_context(None, None);
        let cleared = query(clip_query);
        assert!(cleared.iter().any(|item| item.id == "web-clipper:hint"));
        assert!(
            cleared
                .iter()
                .all(|item| item.id != "web-clipper:clean-url")
        );

        let source = dir.join("vscode");
        std::fs::create_dir_all(source.join("lang")).expect("snippet dir");
        std::fs::write(
            source.join("lang").join("rust.json"),
            "{\n  \"Fn\": {\n    \"prefix\": \"fn\",\n    \"body\": \"fn ${1:name}() {\\n    $0\\n}\"\n  }\n}\n",
        )
        .expect("snippet file");
        let report = hub
            .import_vscode_snippets(&source)
            .expect("import snippets");
        assert_eq!(report.imported, 1);
        assert_eq!(report.updated, 0);
        let snippet = hub.get_snippet("vscode:rust:fn").expect("imported snippet");
        assert!(snippet.body.contains("${1:name}"));
        let _sources = hub.discover_vscode_snippet_sources();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn reload_from_disk_refreshes_core_builtins_and_browser_sources() {
        let dir = TestTemp::new("spark-hub-reload");
        let hub = PluginHub::new(dir.to_path_buf(), None);
        assert!(hub.is_core_enabled("clipboard"));
        assert!(
            hub.list_browser_sources()
                .iter()
                .any(|source| source.id == "edge" && source.enabled)
        );
        std::fs::write(
            dir.path().join("plugins_state.json"),
            r#"{"clipboard":false,"snippets":false}"#,
        )
        .expect("state");
        std::fs::write(dir.path().join("browser_sources.json"), r#"{"edge":false}"#)
            .expect("browsers");
        let clipboard = std::sync::Arc::new(
            spark_core::ClipboardStore::open_in_memory().expect("memory clipboard"),
        );
        let engine = spark_core::SparkEngine::new(
            clipboard,
            std::sync::Arc::new(PluginHub::new(dir.to_path_buf(), None))
                as std::sync::Arc<dyn spark_core::AsyncPluginProvider>,
        );
        hub.reload_from_disk(&engine);
        assert!(!hub.is_core_enabled("clipboard"));
        assert!(!engine.is_core_plugin_enabled("clipboard"));
        assert!(
            hub.list_cards()
                .iter()
                .any(|card| card.id == "snippets" && !card.enabled)
        );
        assert!(
            hub.list_browser_sources()
                .iter()
                .any(|source| source.id == "edge" && !source.enabled)
        );
    }
}
