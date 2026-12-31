//! Persisted enablement registry for first-party plugins.

use std::collections::BTreeMap;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::{Arc, Mutex};

use anyhow::Context;
use serde::{Deserialize, Serialize};
use spark_core::{
    AsyncPluginProvider, PluginActionOutcome, PluginTriggerMeta, QueryContext, SearchItem,
};
use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;

use crate::archive_compress::ArchiveCompressPlugin;
use crate::bitwarden::BitwardenPlugin;
use crate::bookmarks::BookmarksPlugin;
use crate::browser_config::{BrowserSourceCard, BrowserSourceStore};
use crate::browser_history::BrowserHistoryPlugin;
use crate::browser_tabs::{self, ActiveBrowserTab, BrowserTabsPlugin};
use crate::case_converter::CaseConverterPlugin;
use crate::color_picker::{self, ColorConverterPlugin};
use crate::docker_manager::DockerManagerPlugin;
use crate::editor_projects::EditorProjectsPlugin;
use crate::hash_tools::HashToolsPlugin;
use crate::image_tools::ImageToolsPlugin;
use crate::jwt_cert::JwtCertPlugin;
use crate::k8s_manager::{self, K8sManagerPlugin};
use crate::kill_process::KillProcessPlugin;
use crate::live_grep::LiveGrepPlugin;
use crate::menu_bar::MenuBarPlugin;
use crate::ocr_qr::OcrQrPlugin;
use crate::os_system::OsSystemPlugin;
use crate::pdf_tools::PdfToolsPlugin;
use crate::pkg_registry::{CrateRegistryPlugin, NpmRegistryPlugin};
use crate::port_killer::PortKillerPlugin;
use crate::process_manager::ProcessManagerPlugin;
use crate::qr_code::QrCodePlugin;
use crate::quicklinks::{QuicklinkEntry, QuicklinksPlugin};
use crate::snippets::{
    self, SnippetEntry, SnippetImportReport, SnippetImportSource, SnippetsPlugin,
};
use crate::ssh_connect::SshConnectPlugin;
use crate::tailscale::TailscalePlugin;
use crate::totp_vault::TotpVaultPlugin;
use crate::util::{self, BuiltinPlugin};
use crate::web_clipper::WebClipperPlugin;
use crate::window_manager::WindowManagerPlugin;
use crate::window_switcher::WindowSwitcherPlugin;

const STATE_FILE: &str = "plugins_state.json";

/// User-facing description of a built-in plugin and whether it is enabled.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginToggleInfo {
    pub id: String,
    pub name: String,
    pub description: String,
    pub trigger: String,
    pub icon_key: String,
    pub accent_hex: String,
    pub category: String,
    pub enabled: bool,
}

/// Fan-out host for the built-in plugins. Enablement is persisted in `plugins_state.json`.
pub struct BuiltinPluginRegistry {
    config_dir: PathBuf,
    enabled: Mutex<BTreeMap<String, bool>>,
    sources: Arc<BrowserSourceStore>,
    #[cfg(test)]
    bookmarks: Arc<BookmarksPlugin>,
    #[cfg(test)]
    history: Arc<BrowserHistoryPlugin>,
    snippets_io: Arc<Mutex<()>>,
    live_grep: Arc<LiveGrepPlugin>,
    menu_bar: Arc<MenuBarPlugin>,
    quicklinks: Arc<QuicklinksPlugin>,
    window_manager: Arc<WindowManagerPlugin>,
    hash_tools: Arc<HashToolsPlugin>,
    archive_compress: Arc<ArchiveCompressPlugin>,
    process_manager: Arc<ProcessManagerPlugin>,
    bitwarden: Arc<BitwardenPlugin>,
    browser_tabs: Arc<BrowserTabsPlugin>,
    qr_code: Arc<QrCodePlugin>,
    crate_registry: Arc<CrateRegistryPlugin>,
    npm_registry: Arc<NpmRegistryPlugin>,
    web_clipper: Arc<WebClipperPlugin>,
    totp_vault: Arc<TotpVaultPlugin>,
    jwt_cert: Arc<JwtCertPlugin>,
    image_tools: Arc<ImageToolsPlugin>,
    pdf_tools: Arc<PdfToolsPlugin>,
    ocr_qr: Arc<OcrQrPlugin>,
    plugins: Vec<Arc<dyn BuiltinPlugin>>,
}

impl BuiltinPluginRegistry {
    pub fn new(config_dir: PathBuf) -> Self {
        let sources = Arc::new(BrowserSourceStore::new(&config_dir));
        let bookmarks = BookmarksPlugin::new(Arc::clone(&sources));
        let history = BrowserHistoryPlugin::new(Arc::clone(&sources));
        let snippets_io = Arc::new(Mutex::new(()));
        let live_grep = Arc::new(LiveGrepPlugin::new());
        let menu_bar = Arc::new(MenuBarPlugin::new());
        let quicklinks = Arc::new(QuicklinksPlugin::new(config_dir.clone()));
        let window_manager = Arc::new(WindowManagerPlugin::new());
        let hash_tools = Arc::new(HashToolsPlugin::new());
        let archive_compress = Arc::new(ArchiveCompressPlugin::new());
        let process_manager = Arc::new(ProcessManagerPlugin::new());
        let bitwarden = Arc::new(BitwardenPlugin::new());
        let browser_tabs = Arc::new(BrowserTabsPlugin::new(Arc::clone(&sources)));
        let qr_code = Arc::new(QrCodePlugin::new());
        let crate_registry = Arc::new(CrateRegistryPlugin::new());
        let npm_registry = Arc::new(NpmRegistryPlugin::new());
        let web_clipper = Arc::new(WebClipperPlugin::new());
        let totp_vault = Arc::new(TotpVaultPlugin::new(config_dir.clone()));
        let jwt_cert = Arc::new(JwtCertPlugin::new());
        let image_tools = Arc::new(ImageToolsPlugin::new());
        let pdf_tools = Arc::new(PdfToolsPlugin::new());
        let ocr_qr = Arc::new(OcrQrPlugin::new());
        let plugins = installed_plugins(
            &config_dir,
            &bookmarks,
            &history,
            Arc::clone(&snippets_io),
            &live_grep,
            &menu_bar,
            &quicklinks,
            &window_manager,
            &hash_tools,
            &archive_compress,
            &process_manager,
            &bitwarden,
            &browser_tabs,
            &qr_code,
            &crate_registry,
            &npm_registry,
            &web_clipper,
            &totp_vault,
            &jwt_cert,
            &image_tools,
            &pdf_tools,
            &ocr_qr,
        );
        let enabled = load_state(&config_dir.join(STATE_FILE), &plugins);
        Self {
            config_dir,
            enabled: Mutex::new(enabled),
            sources,
            #[cfg(test)]
            bookmarks,
            #[cfg(test)]
            history,
            snippets_io,
            live_grep,
            menu_bar,
            quicklinks,
            window_manager,
            hash_tools,
            archive_compress,
            process_manager,
            bitwarden,
            browser_tabs,
            qr_code,
            crate_registry,
            npm_registry,
            web_clipper,
            totp_vault,
            jwt_cert,
            image_tools,
            pdf_tools,
            ocr_qr,
            plugins,
        }
    }

    /// Browser source rows in stable order. Missing or corrupt config means every browser is on.
    pub fn list_browser_sources(&self) -> Vec<BrowserSourceCard> {
        self.sources.list()
    }

    /// Persist one browser switch and immediately clear bookmark and history caches.
    pub fn set_browser_source_enabled(
        &self,
        id: &str,
        enabled: bool,
    ) -> anyhow::Result<Vec<BrowserSourceCard>> {
        self.sources.set_enabled(id, enabled)
    }

    pub fn snippets_file_path(&self) -> PathBuf {
        snippets::stored_file_path(&self.config_dir)
    }

    pub fn list_snippets(&self) -> Vec<SnippetEntry> {
        let path = self.snippets_file_path();
        let _guard = util::lock(&self.snippets_io);
        snippets::list_entries(&path)
    }

    /// Loads one snippet by id so the host can open the interactive fill sheet.
    pub fn get_snippet(&self, id: &str) -> Option<SnippetEntry> {
        let path = self.snippets_file_path();
        let _guard = util::lock(&self.snippets_io);
        snippets::list_entries(&path)
            .into_iter()
            .find(|snippet| snippet.id == id)
    }

    pub fn upsert_snippet(
        &self,
        id: Option<String>,
        name: String,
        keywords: Vec<String>,
        body: String,
    ) -> anyhow::Result<Vec<SnippetEntry>> {
        let path = self.snippets_file_path();
        let _guard = util::lock(&self.snippets_io);
        snippets::upsert_entry(&path, id, name, keywords, body)
    }

    pub fn delete_snippet(&self, id: &str) -> anyhow::Result<Vec<SnippetEntry>> {
        let path = self.snippets_file_path();
        let _guard = util::lock(&self.snippets_io);
        snippets::delete_entry(&path, id)
    }

    pub fn discover_vscode_snippet_sources(&self) -> Vec<SnippetImportSource> {
        snippets::discover_vscode_snippet_sources()
    }

    pub fn import_vscode_snippets(&self, path: &Path) -> anyhow::Result<SnippetImportReport> {
        let plugin = SnippetsPlugin::new(self.config_dir.clone(), Arc::clone(&self.snippets_io));
        plugin.import_vscode_path(path)
    }

    pub fn quicklinks_file_path(&self) -> PathBuf {
        self.quicklinks.file_path()
    }

    pub fn list_quicklinks(&self) -> Vec<QuicklinkEntry> {
        self.quicklinks.list_entries()
    }

    pub fn upsert_quicklink(
        &self,
        id: Option<String>,
        name: String,
        keyword: String,
        url_template: String,
    ) -> anyhow::Result<Vec<QuicklinkEntry>> {
        self.quicklinks
            .upsert_entry(id, name, keyword, url_template)
    }

    pub fn delete_quicklink(&self, id: &str) -> anyhow::Result<Vec<QuicklinkEntry>> {
        self.quicklinks.delete_entry(id)
    }

    /// Frontmost app to snap. `None`, `0`, and negative pids clear the target.
    pub fn set_window_manager_target(&self, pid: Option<i32>) {
        self.window_manager.set_target_app(pid);
    }

    /// Remember the directory Live Grep should search. `None` clears the override.
    pub fn set_grep_root(&self, root: Option<PathBuf>) {
        self.live_grep.set_grep_root(root);
    }

    /// Push the frontmost directory and selection into context-aware plugins.
    ///
    /// `None` keeps the current Live Grep root. Every other context-aware plugin
    /// takes the new directory and selection, including a cleared selection.
    pub fn set_active_context(&self, active_dir: Option<PathBuf>, selected_files: Vec<PathBuf>) {
        if let Some(root) = active_dir.as_ref() {
            self.live_grep.set_grep_root(Some(root.clone()));
        }
        self.hash_tools.set_selected_files(selected_files.clone());
        self.archive_compress
            .set_active_context(active_dir.clone(), selected_files.clone());
        self.crate_registry
            .set_active_context(active_dir.clone(), selected_files.clone());
        self.npm_registry
            .set_active_context(active_dir.clone(), selected_files.clone());
        self.jwt_cert
            .set_active_context(active_dir.clone(), selected_files.clone());
        self.image_tools
            .set_active_context(active_dir.clone(), selected_files.clone());
        self.pdf_tools
            .set_active_context(active_dir.clone(), selected_files.clone());
        self.ocr_qr.set_active_context(active_dir, selected_files);
    }

    /// Fan the frontmost browser and its active tab out to tab, QR, clip, and vault plugins.
    pub fn set_active_browser_context(
        &self,
        bundle_id: Option<String>,
        active_tab: Option<ActiveBrowserTab>,
    ) {
        let title = active_tab.as_ref().map(|tab| tab.title.clone());
        let url = active_tab.as_ref().map(|tab| tab.url.clone());
        self.browser_tabs.set_frontmost_browser(bundle_id.clone());
        self.browser_tabs.set_active_tab(active_tab);
        self.qr_code
            .set_active_browser_tab(title.clone(), url.clone());
        self.web_clipper
            .set_active_browser_tab(title, url.clone(), bundle_id);
        self.bitwarden.set_active_browser_url(url.clone());
        self.totp_vault.set_active_browser_url(url);
    }

    /// The Live Grep root, or the working directory / home directory when unset.
    pub fn grep_root(&self) -> PathBuf {
        self.live_grep.grep_root()
    }

    /// App that was frontmost before the launcher opened. `None` clears it.
    pub fn set_menu_bar_target(&self, pid: Option<i32>, app_name: Option<String>) {
        self.menu_bar.set_target_app(pid, app_name);
    }

    pub fn list_plugins(&self) -> Vec<PluginToggleInfo> {
        self.plugins
            .iter()
            .map(|plugin| toggle_info(plugin.meta(), self.is_enabled(plugin.meta().id)))
            .collect()
    }

    pub fn is_enabled(&self, id: &str) -> bool {
        util::lock(&self.enabled).get(id).copied().unwrap_or(false)
    }

    pub fn set_enabled(&self, id: &str, enabled: bool) -> anyhow::Result<()> {
        let mut state = util::lock(&self.enabled);
        if !state.contains_key(id) {
            anyhow::bail!("unknown plugin `{id}`");
        }
        let previous = state[id];
        state.insert(id.to_owned(), enabled);
        if let Err(err) = persist_state(&self.config_dir.join(STATE_FILE), &state) {
            state.insert(id.to_owned(), previous);
            return Err(err);
        }
        Ok(())
    }

    fn matching(&self, ctx: &QueryContext) -> Vec<Arc<dyn BuiltinPlugin>> {
        let trigger = util::normalized_trigger(ctx);
        let text = util::search_text(ctx);
        self.plugins
            .iter()
            .filter(|plugin| self.is_enabled(plugin.meta().id))
            .filter(|plugin| match trigger {
                Some(trigger) => plugin.meta().trigger.eq_ignore_ascii_case(trigger),
                None => self.matches_untriggered(plugin.meta().id, text),
            })
            .cloned()
            .collect()
    }

    fn matches_untriggered(&self, id: &str, text: &str) -> bool {
        match id {
            "os-system" | "window-manager" => true,
            "quicklinks" => self.quicklinks.matches_global(text),
            "color-converter" => color_picker::looks_like_color(text),
            "hash-tools" => self.hash_tools.matches_global(text),
            "archive-compress" => self.archive_compress.matches_global_query(text),
            "process-manager" => {
                self.process_manager.meta().id == id
                    && ProcessManagerPlugin::matches_global_query(text)
            }
            "port-killer" => PortKillerPlugin::matches_global_query(text),
            "browser-tabs" => browser_tabs::matches_global_query(text),
            "qr-code" => self.qr_code.matches_global_query(text),
            "docker-manager" => DockerManagerPlugin::matches_global_query(text),
            "k8s-manager" => k8s_manager::matches_global_query(text),
            "ssh-connect" => SshConnectPlugin::matches_global_query(text),
            "web-clipper" => self.web_clipper.matches_global_query(text),
            "totp-vault" => self.totp_vault.matches_global_query(text),
            "jwt-cert" => self.jwt_cert.matches_global_query(text),
            "image-tools" => self.image_tools.matches_global_query(text),
            "pdf-tools" => self.pdf_tools.matches_global_query(text),
            "ocr-qr" => self.ocr_qr.matches_global_query(text),
            "bitwarden" => self.bitwarden.matches_global_query(text),
            _ => false,
        }
    }
}

impl AsyncPluginProvider for BuiltinPluginRegistry {
    fn static_triggers(&self) -> Vec<PluginTriggerMeta> {
        self.plugins
            .iter()
            .filter(|plugin| self.is_enabled(plugin.meta().id))
            .map(|plugin| {
                let meta = plugin.meta();
                PluginTriggerMeta {
                    plugin_id: meta.id.to_owned(),
                    name: meta.name.to_owned(),
                    trigger: meta.trigger.to_owned(),
                    icon_key: meta.icon_key.to_owned(),
                    accent_hex: meta.accent_hex.to_owned(),
                    placeholder: meta.placeholder.to_owned(),
                    debounce_ms: meta.debounce_ms,
                }
            })
            .collect()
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
            let selected = self.matching(&ctx);
            if selected.is_empty() {
                return Vec::new();
            }
            let limit = ctx.limit;
            let mut tasks = JoinSet::new();
            for plugin in selected {
                let ctx = ctx.clone();
                let cancel = cancel.clone();
                tasks.spawn(async move {
                    tokio::select! {
                        biased;
                        _ = cancel.cancelled() => Vec::new(),
                        items = plugin.query(&ctx, &cancel) => items,
                    }
                });
            }
            let mut items = Vec::new();
            loop {
                tokio::select! {
                    biased;
                    _ = cancel.cancelled() => {
                        tasks.abort_all();
                        break;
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
            util::finalize(items, limit)
        })
    }

    fn execute<'a>(
        &'a self,
        plugin_id: &'a str,
        action_id: &'a str,
        payload: &'a str,
        cancel: CancellationToken,
    ) -> Pin<Box<dyn Future<Output = anyhow::Result<PluginActionOutcome>> + Send + 'a>> {
        let plugin_id = plugin_id.to_owned();
        let action_id = action_id.to_owned();
        let payload = payload.to_owned();
        Box::pin(async move {
            if cancel.is_cancelled() {
                anyhow::bail!("cancelled");
            }
            let Some(plugin) = self
                .plugins
                .iter()
                .find(|plugin| plugin.meta().id == plugin_id)
            else {
                anyhow::bail!("unknown plugin `{plugin_id}`");
            };
            if !self.is_enabled(&plugin_id) {
                anyhow::bail!("plugin `{plugin_id}` is disabled");
            }
            plugin.execute(&action_id, &payload, &cancel).await
        })
    }
}

#[allow(clippy::too_many_arguments)]
fn installed_plugins(
    config_dir: &Path,
    bookmarks: &Arc<BookmarksPlugin>,
    history: &Arc<BrowserHistoryPlugin>,
    snippets_io: Arc<Mutex<()>>,
    live_grep: &Arc<LiveGrepPlugin>,
    menu_bar: &Arc<MenuBarPlugin>,
    quicklinks: &Arc<QuicklinksPlugin>,
    window_manager: &Arc<WindowManagerPlugin>,
    hash_tools: &Arc<HashToolsPlugin>,
    archive_compress: &Arc<ArchiveCompressPlugin>,
    process_manager: &Arc<ProcessManagerPlugin>,
    bitwarden: &Arc<BitwardenPlugin>,
    browser_tabs: &Arc<BrowserTabsPlugin>,
    qr_code: &Arc<QrCodePlugin>,
    crate_registry: &Arc<CrateRegistryPlugin>,
    npm_registry: &Arc<NpmRegistryPlugin>,
    web_clipper: &Arc<WebClipperPlugin>,
    totp_vault: &Arc<TotpVaultPlugin>,
    jwt_cert: &Arc<JwtCertPlugin>,
    image_tools: &Arc<ImageToolsPlugin>,
    pdf_tools: &Arc<PdfToolsPlugin>,
    ocr_qr: &Arc<OcrQrPlugin>,
) -> Vec<Arc<dyn BuiltinPlugin>> {
    vec![
        Arc::new(OsSystemPlugin::new(config_dir.to_path_buf())),
        bookmarks.clone(),
        history.clone(),
        Arc::new(KillProcessPlugin::new()),
        Arc::new(SnippetsPlugin::new(config_dir.to_path_buf(), snippets_io)),
        Arc::new(EditorProjectsPlugin::new()),
        bitwarden.clone(),
        Arc::new(TailscalePlugin::new()),
        Arc::new(CaseConverterPlugin::new()),
        Arc::new(ColorConverterPlugin::new()),
        live_grep.clone(),
        Arc::new(WindowSwitcherPlugin::new()),
        menu_bar.clone(),
        quicklinks.clone(),
        window_manager.clone(),
        hash_tools.clone(),
        archive_compress.clone(),
        process_manager.clone(),
        Arc::new(PortKillerPlugin::new()),
        browser_tabs.clone(),
        qr_code.clone(),
        Arc::new(DockerManagerPlugin::new()),
        Arc::new(K8sManagerPlugin::new()),
        Arc::new(SshConnectPlugin::new()),
        crate_registry.clone(),
        npm_registry.clone(),
        web_clipper.clone(),
        totp_vault.clone(),
        jwt_cert.clone(),
        image_tools.clone(),
        pdf_tools.clone(),
        ocr_qr.clone(),
    ]
}

fn toggle_info(meta: &util::PluginMeta, enabled: bool) -> PluginToggleInfo {
    PluginToggleInfo {
        id: meta.id.to_owned(),
        name: meta.name.to_owned(),
        description: meta.description.to_owned(),
        trigger: meta.trigger.to_owned(),
        icon_key: meta.icon_key.to_owned(),
        accent_hex: meta.accent_hex.to_owned(),
        category: meta.category.to_owned(),
        enabled,
    }
}

fn default_state(plugins: &[Arc<dyn BuiltinPlugin>]) -> BTreeMap<String, bool> {
    plugins
        .iter()
        .map(|plugin| (plugin.meta().id.to_owned(), true))
        .collect()
}

fn load_state(path: &Path, plugins: &[Arc<dyn BuiltinPlugin>]) -> BTreeMap<String, bool> {
    let mut state = default_state(plugins);
    let Ok(bytes) = std::fs::read(path) else {
        return state;
    };
    let Ok(value) = serde_json::from_slice::<serde_json::Value>(&bytes) else {
        return default_state(plugins);
    };
    let Some(object) = value.as_object() else {
        return default_state(plugins);
    };
    for (id, flag) in object {
        if state.contains_key(id)
            && let Some(enabled) = flag.as_bool()
        {
            state.insert(id.clone(), enabled);
        }
    }
    state
}

fn persist_state(path: &Path, state: &BTreeMap<String, bool>) -> anyhow::Result<()> {
    let mut merged: BTreeMap<String, serde_json::Value> = std::fs::read(path)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default();
    for (id, enabled) in state {
        merged.insert(id.clone(), serde_json::Value::Bool(*enabled));
    }
    let bytes = serde_json::to_vec_pretty(&merged).context("encode plugin state")?;
    util::write_atomic(path, &bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use spark_core::AsyncPluginProvider;

    fn ctx(trigger: Option<&str>, terms: &str) -> QueryContext {
        QueryContext {
            generation: 1,
            raw_query: match trigger {
                Some(trigger) if terms.is_empty() => trigger.to_owned(),
                Some(trigger) => format!("{trigger} {terms}"),
                None => terms.to_owned(),
            },
            trigger: trigger.map(str::to_owned),
            terms: terms.to_owned(),
            limit: 50,
        }
    }

    #[test]
    fn defaults_are_all_enabled_and_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let registry = BuiltinPluginRegistry::new(dir.path().to_path_buf());
        let listed = registry.list_plugins();
        assert_eq!(listed.len(), 32);
        assert!(listed.iter().all(|plugin| plugin.enabled));
        assert!(registry.is_enabled("os-system"));
        assert!(registry.is_enabled("tailscale"));
        assert!(registry.is_enabled("window-switcher"));
        assert!(registry.is_enabled("menu-bar"));
        assert!(!registry.is_enabled("missing"));
        let ids: Vec<_> = listed.iter().map(|plugin| plugin.id.as_str()).collect();
        assert_eq!(
            ids,
            [
                "os-system",
                "bookmarks",
                "browser-history",
                "kill-process",
                "snippets",
                "editor-projects",
                "bitwarden",
                "tailscale",
                "case-converter",
                "color-converter",
                "live-grep",
                "window-switcher",
                "menu-bar",
                "quicklinks",
                "window-manager",
                "hash-tools",
                "archive-compress",
                "process-manager",
                "port-killer",
                "browser-tabs",
                "qr-code",
                "docker-manager",
                "k8s-manager",
                "ssh-connect",
                "crate-registry",
                "npm-registry",
                "web-clipper",
                "totp-vault",
                "jwt-cert",
                "image-tools",
                "pdf-tools",
                "ocr-qr",
            ]
        );
        let triggers = registry.static_triggers();
        assert_eq!(triggers.len(), listed.len());
        for plugin in &listed {
            assert!(
                triggers.iter().any(|trigger| {
                    trigger.plugin_id == plugin.id && trigger.trigger == plugin.trigger
                }),
                "{}",
                plugin.id
            );
        }

        registry.set_enabled("bookmarks", false).unwrap();
        let reloaded = BuiltinPluginRegistry::new(dir.path().to_path_buf());
        assert!(!reloaded.is_enabled("bookmarks"));
        assert!(reloaded.is_enabled("snippets"));
        let triggers = reloaded.static_triggers();
        assert_eq!(triggers.len(), 31);
        assert!(
            triggers
                .iter()
                .all(|trigger| trigger.plugin_id != "bookmarks")
        );
    }

    #[test]
    fn partial_and_corrupt_state_files() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join(STATE_FILE),
            r#"{"snippets":false,"unknown":false}"#,
        )
        .unwrap();
        let registry = BuiltinPluginRegistry::new(dir.path().to_path_buf());
        assert!(!registry.is_enabled("snippets"));
        assert!(registry.is_enabled("bitwarden"));

        std::fs::write(dir.path().join(STATE_FILE), "{").unwrap();
        let registry = BuiltinPluginRegistry::new(dir.path().to_path_buf());
        assert!(registry.list_plugins().iter().all(|plugin| plugin.enabled));
    }

    #[test]
    fn unknown_plugin_is_rejected() {
        let dir = tempfile::tempdir().unwrap();
        let registry = BuiltinPluginRegistry::new(dir.path().to_path_buf());
        let err = registry.set_enabled("nope", false).unwrap_err();
        assert!(err.to_string().contains("unknown plugin"));
        assert!(!dir.path().join(STATE_FILE).exists());
    }

    #[tokio::test]
    async fn disabled_snippets_do_not_touch_disk() {
        let dir = tempfile::tempdir().unwrap();
        let registry = BuiltinPluginRegistry::new(dir.path().to_path_buf());
        registry.set_enabled("snippets", false).unwrap();
        let items = registry
            .query(ctx(Some("snip"), ""), CancellationToken::new())
            .await;
        assert!(items.is_empty());
        assert!(!dir.path().join("snippets.json").exists());
        let err = registry
            .execute("snippets", "expand", "date", CancellationToken::new())
            .await
            .unwrap_err();
        assert!(err.to_string().contains("disabled"));
        assert!(!dir.path().join("snippets.json").exists());
    }

    #[tokio::test]
    async fn pre_cancelled_query_does_not_seed_snippets() {
        let dir = tempfile::tempdir().unwrap();
        let registry = BuiltinPluginRegistry::new(dir.path().to_path_buf());
        let cancel = CancellationToken::new();
        cancel.cancel();
        let items = registry.query(ctx(Some("snip"), ""), cancel).await;
        assert!(items.is_empty());
        assert!(!dir.path().join("snippets.json").exists());
    }

    #[tokio::test]
    async fn global_dark_query_stays_on_system_and_snip_trigger_lists_snippets() {
        let dir = tempfile::tempdir().unwrap();
        let registry = BuiltinPluginRegistry::new(dir.path().to_path_buf());
        let dark = registry
            .query(ctx(None, "dark mode"), CancellationToken::new())
            .await;
        assert!(!dark.is_empty());
        assert!(dark.iter().all(|item| item.id.starts_with("os-system:")));
        assert!(dark.iter().any(|item| item.title.contains("Dark")));

        let snippets = registry
            .query(ctx(Some("SNIP"), ""), CancellationToken::new())
            .await;
        assert!(snippets.len() >= 6);
        assert!(snippets.iter().all(|item| item.id.starts_with("snippets:")));
        assert!(dir.path().join("snippets.json").is_file());
    }

    #[tokio::test]
    async fn limit_zero_means_fifty_and_explicit_limit_truncates() {
        let dir = tempfile::tempdir().unwrap();
        let registry = BuiltinPluginRegistry::new(dir.path().to_path_buf());
        let mut wide = ctx(Some("snip"), "");
        wide.limit = 0;
        let items = registry.query(wide, CancellationToken::new()).await;
        assert_eq!(items.len(), 6);

        let mut narrow = ctx(Some("snip"), "");
        narrow.limit = 1;
        let items = registry.query(narrow, CancellationToken::new()).await;
        assert_eq!(items.len(), 1);
    }

    #[tokio::test]
    async fn execute_unknown_plugin_errors() {
        let dir = tempfile::tempdir().unwrap();
        let registry = BuiltinPluginRegistry::new(dir.path().to_path_buf());
        let err = registry
            .execute("missing", "go", "", CancellationToken::new())
            .await
            .unwrap_err();
        assert!(err.to_string().contains("unknown plugin"));
    }

    #[test]
    fn browser_sources_round_trip_and_clear_both_caches() {
        let dir = tempfile::tempdir().unwrap();
        let registry = BuiltinPluginRegistry::new(dir.path().to_path_buf());
        let cards = registry.list_browser_sources();
        assert_eq!(cards.len(), 7);
        assert!(cards.iter().all(|card| card.enabled));
        assert_eq!(cards[0].id, "chrome");
        assert_eq!(cards[0].name, "Chrome");
        assert!(!dir.path().join("browser_sources.json").exists());

        registry.bookmarks.prime_cache_for_test();
        registry.history.prime_cache_for_test();
        assert!(registry.bookmarks.cache_is_primed());
        assert!(registry.history.cache_is_primed());
        registry.set_browser_source_enabled("chrome", true).unwrap();
        assert!(registry.bookmarks.cache_is_primed());

        let updated = registry
            .set_browser_source_enabled("Firefox", false)
            .unwrap();
        assert!(
            updated
                .iter()
                .any(|card| card.id == "firefox" && !card.enabled)
        );
        assert!(!registry.bookmarks.cache_is_primed());
        assert!(!registry.history.cache_is_primed());
        let reloaded = BuiltinPluginRegistry::new(dir.path().to_path_buf());
        assert!(
            reloaded
                .list_browser_sources()
                .iter()
                .any(|card| card.id == "firefox" && !card.enabled)
        );
        let err = registry
            .set_browser_source_enabled("opera", true)
            .unwrap_err();
        assert!(err.to_string().contains("unknown browser source"));

        let history = registry
            .static_triggers()
            .into_iter()
            .find(|trigger| trigger.plugin_id == "browser-history")
            .unwrap();
        assert_eq!(history.name, "Browser History");
        assert_eq!(history.trigger, "bh");
        assert_eq!(history.icon_key, "globe");
        assert_eq!(history.placeholder, "Search browser history");
        assert_eq!(history.debounce_ms, 60);
        let info = registry
            .list_plugins()
            .into_iter()
            .find(|plugin| plugin.id == "browser-history")
            .unwrap();
        assert_eq!(info.category, "Web");
    }

    #[test]
    fn snippet_registry_crud_matches_the_public_contract() {
        let dir = tempfile::tempdir().unwrap();
        let registry = BuiltinPluginRegistry::new(dir.path().to_path_buf());
        assert_eq!(
            registry.snippets_file_path(),
            dir.path().join("snippets.json")
        );
        let listed = registry.list_snippets();
        assert_eq!(listed.len(), 6);
        assert_eq!(registry.get_snippet("date").unwrap().body, "{date}");
        assert!(registry.get_snippet("missing-snippet").is_none());
        assert!(!registry.snippets_file_path().exists());
        assert!(registry.delete_snippet("missing").is_err());
        assert!(!registry.snippets_file_path().exists());
        assert!(
            registry
                .upsert_snippet(None, " ".into(), vec![], "x".into())
                .is_err()
        );

        let created = registry
            .upsert_snippet(
                None,
                "Greeting".into(),
                vec!["hi".into()],
                "hello there".into(),
            )
            .unwrap();
        let greeting = created
            .iter()
            .find(|snippet| snippet.name == "Greeting")
            .unwrap();
        assert_eq!(greeting.id, "greeting");
        assert_eq!(greeting.keywords, vec!["hi".to_owned()]);
        let updated = registry
            .upsert_snippet(
                Some(greeting.id.clone()),
                "Greeting".into(),
                vec!["hi".into(), "hello".into()],
                "hello".into(),
            )
            .unwrap();
        assert_eq!(
            updated
                .iter()
                .find(|snippet| snippet.id == "greeting")
                .unwrap()
                .body,
            "hello"
        );
        assert_eq!(registry.get_snippet("greeting").unwrap().body, "hello");
        let deleted = registry.delete_snippet("greeting").unwrap();
        assert!(registry.get_snippet("greeting").is_none());
        assert!(deleted.iter().all(|snippet| snippet.id != "greeting"));
        assert_eq!(registry.list_snippets().len(), deleted.len());
    }

    #[test]
    fn registry_imports_vscode_snippets_without_duplicates() {
        let dir = tempfile::tempdir().unwrap();
        let registry = BuiltinPluginRegistry::new(dir.path().to_path_buf());
        let source = dir.path().join("in");
        std::fs::create_dir_all(source.join("lang")).unwrap();
        std::fs::write(
            source.join("lang").join("rust.json"),
            "{\n  \"Fn\": {\n    \"prefix\": \"fn\",\n    \"body\": \"fn ${1:name}() {\\n    $0\\n}\"\n  }\n}\n",
        )
        .unwrap();
        let report = registry.import_vscode_snippets(&source).unwrap();
        assert_eq!(report.imported, 1);
        assert_eq!(report.updated, 0);
        let snippet = registry.get_snippet("vscode:rust:fn").unwrap();
        assert!(snippet.body.contains("${1:name}"));
        assert!(snippet.body.contains("$0"));
        assert!(snippet.keywords.iter().any(|keyword| keyword == "rust"));
        registry
            .upsert_snippet(None, "Hand".into(), vec!["hand".into()], "keep".into())
            .unwrap();
        let again = registry.import_vscode_snippets(&source).unwrap();
        assert_eq!(again.imported, 0);
        assert_eq!(again.updated, 1);
        assert_eq!(
            registry.get_snippet("vscode:rust:fn").unwrap().body,
            snippet.body
        );
        assert_eq!(registry.get_snippet("hand").unwrap().body, "keep");
        let _sources = registry.discover_vscode_snippet_sources();
    }

    #[tokio::test]
    async fn global_hex_uses_color_converter_and_grep_root_round_trips() {
        let dir = tempfile::tempdir().unwrap();
        let registry = BuiltinPluginRegistry::new(dir.path().to_path_buf());
        let colors = registry
            .query(ctx(None, "#006cec"), CancellationToken::new())
            .await;
        assert!(!colors.is_empty());
        assert!(
            colors
                .iter()
                .all(|item| item.id.starts_with("color-converter:"))
        );
        assert!(
            colors
                .iter()
                .all(|item| item.badge.as_deref() == Some("#006CEC"))
        );
        assert!(colors.iter().any(|item| item.title == "blue-600"));

        let plain = registry
            .query(ctx(None, "hello world"), CancellationToken::new())
            .await;
        assert!(plain.iter().all(|item| item.id.starts_with("os-system:")));

        let root = tempfile::tempdir().unwrap();
        registry.set_grep_root(Some(root.path().to_path_buf()));
        assert_eq!(registry.grep_root(), root.path());
        registry.set_grep_root(None);
        assert!(registry.grep_root().is_dir());
        assert_ne!(registry.grep_root(), root.path());
    }

    #[test]
    fn quicklinks_and_window_manager_are_installed_and_discoverable() {
        let dir = tempfile::tempdir().unwrap();
        let registry = BuiltinPluginRegistry::new(dir.path().to_path_buf());
        let listed = registry.list_plugins();
        let quicklinks = listed
            .iter()
            .find(|plugin| plugin.id == "quicklinks")
            .unwrap();
        assert_eq!(quicklinks.trigger, "ql");
        assert_eq!(quicklinks.name, "Quicklinks");
        assert!(quicklinks.enabled);
        let window_manager = listed
            .iter()
            .find(|plugin| plugin.id == "window-manager")
            .unwrap();
        assert_eq!(window_manager.trigger, "wm");
        assert_eq!(window_manager.name, "Window Management");
        assert!(window_manager.enabled);

        let triggers = registry.static_triggers();
        assert!(
            triggers
                .iter()
                .any(|trigger| trigger.plugin_id == "quicklinks" && trigger.trigger == "ql")
        );
        assert!(
            triggers
                .iter()
                .any(|trigger| trigger.plugin_id == "window-manager" && trigger.trigger == "wm")
        );
    }

    #[tokio::test]
    async fn triggers_for_quicklinks_and_window_manager_are_routed() {
        let dir = tempfile::tempdir().unwrap();
        let registry = BuiltinPluginRegistry::new(dir.path().to_path_buf());
        let quicklinks = registry
            .query(ctx(Some("ql"), ""), CancellationToken::new())
            .await;
        assert!(quicklinks.len() >= 3);
        assert!(
            quicklinks
                .iter()
                .all(|item| item.id.starts_with("quicklinks:"))
        );
        let layouts = registry
            .query(ctx(Some("wm"), "left half"), CancellationToken::new())
            .await;
        assert!(
            layouts
                .iter()
                .any(|item| item.id == "window-manager:left-half")
        );
        assert!(
            layouts
                .iter()
                .all(|item| item.id.starts_with("window-manager:"))
        );
    }

    #[tokio::test]
    async fn global_queries_route_quicklinks_and_window_manager_without_noise() {
        let dir = tempfile::tempdir().unwrap();
        let registry = BuiltinPluginRegistry::new(dir.path().to_path_buf());
        let crates = registry
            .query(ctx(None, "crate tokio"), CancellationToken::new())
            .await;
        assert!(crates.iter().any(|item| item.id.starts_with("quicklinks:")));
        assert!(
            crates
                .iter()
                .all(|item| !item.id.starts_with("window-manager:"))
        );

        let left = registry
            .query(ctx(None, "左半屏"), CancellationToken::new())
            .await;
        assert!(
            left.iter()
                .any(|item| item.id == "window-manager:left-half")
        );
        assert!(left.iter().all(|item| !item.id.starts_with("quicklinks:")));

        let english = registry
            .query(ctx(None, "left half"), CancellationToken::new())
            .await;
        assert!(
            english
                .iter()
                .any(|item| item.id == "window-manager:left-half")
        );
        assert!(
            english
                .iter()
                .all(|item| !item.id.starts_with("quicklinks:"))
        );

        let quiet = tempfile::tempdir().unwrap();
        let untouched = BuiltinPluginRegistry::new(quiet.path().to_path_buf());
        let noise = untouched
            .query(ctx(None, "hello world"), CancellationToken::new())
            .await;
        assert!(
            noise.iter().all(|item| !item.id.starts_with("quicklinks:")
                && !item.id.starts_with("window-manager:"))
        );
        assert!(!quiet.path().join("quicklinks.json").exists());
    }

    #[test]
    fn quicklink_registry_crud_round_trips() {
        let dir = tempfile::tempdir().unwrap();
        let registry = BuiltinPluginRegistry::new(dir.path().to_path_buf());
        assert_eq!(
            registry.quicklinks_file_path(),
            dir.path().join("quicklinks.json")
        );
        let listed = registry.list_quicklinks();
        assert_eq!(listed.len(), 3);
        assert_eq!(listed[0].keyword, "crate");
        assert!(registry.delete_quicklink("missing").is_err());
        assert!(
            registry
                .upsert_quicklink(None, " ".into(), "x".into(), "https://example.com".into())
                .is_err()
        );

        let created = registry
            .upsert_quicklink(
                None,
                "Example".into(),
                "ex".into(),
                "https://example.com/search?q={query}".into(),
            )
            .unwrap();
        let example = created
            .iter()
            .find(|entry| entry.name == "Example")
            .unwrap();
        assert_eq!(example.keyword, "ex");
        assert_eq!(example.id, "example");
        let updated = registry
            .upsert_quicklink(
                Some(example.id.clone()),
                "Example".into(),
                "ex".into(),
                "https://example.com/{query}".into(),
            )
            .unwrap();
        assert_eq!(
            updated
                .iter()
                .find(|entry| entry.id == "example")
                .unwrap()
                .url_template,
            "https://example.com/{query}"
        );
        let deleted = registry.delete_quicklink("example").unwrap();
        assert!(deleted.iter().all(|entry| entry.id != "example"));
        assert_eq!(registry.list_quicklinks().len(), deleted.len());
    }

    #[test]
    fn window_manager_target_can_be_set_and_cleared() {
        let dir = tempfile::tempdir().unwrap();
        let registry = BuiltinPluginRegistry::new(dir.path().to_path_buf());
        registry.set_window_manager_target(Some(0));
        assert!(registry.window_manager.target_app().is_none());
        registry.set_window_manager_target(Some(-3));
        assert!(registry.window_manager.target_app().is_none());
        registry.set_window_manager_target(None);
        assert!(registry.window_manager.target_app().is_none());
        registry.set_window_manager_target(Some(42));
        assert_eq!(registry.window_manager.target_app(), Some(42));
        registry.set_window_manager_target(None);
        assert!(registry.window_manager.target_app().is_none());
    }

    fn plugin_ids(registry: &BuiltinPluginRegistry, query: &str) -> Vec<&'static str> {
        registry
            .matching(&ctx(None, query))
            .iter()
            .map(|plugin| plugin.meta().id)
            .collect()
    }

    #[test]
    fn hash_zip_and_top_triggers_are_registered() {
        let dir = tempfile::tempdir().unwrap();
        let registry = BuiltinPluginRegistry::new(dir.path().to_path_buf());
        let triggers = registry.static_triggers();
        assert!(
            triggers
                .iter()
                .any(|trigger| trigger.plugin_id == "hash-tools" && trigger.trigger == "hash")
        );
        assert!(
            triggers
                .iter()
                .any(|trigger| trigger.plugin_id == "archive-compress" && trigger.trigger == "zip")
        );
        assert!(
            triggers
                .iter()
                .any(|trigger| trigger.plugin_id == "process-manager" && trigger.trigger == "top")
        );

        for (trigger, id) in [
            ("hash", "hash-tools"),
            ("zip", "archive-compress"),
            ("TOP", "process-manager"),
        ] {
            let matched = registry.matching(&ctx(Some(trigger), ""));
            assert_eq!(matched.len(), 1, "{trigger}");
            assert_eq!(matched[0].meta().id, id);
        }
    }

    #[test]
    fn global_routes_cover_hash_archive_and_processes_without_noise() {
        let dir = tempfile::tempdir().unwrap();
        let registry = BuiltinPluginRegistry::new(dir.path().to_path_buf());
        let workspace = tempfile::tempdir().unwrap();
        let file = workspace.path().join("report.txt");
        std::fs::write(&file, b"notes").unwrap();
        let digest = "ab".repeat(32);

        assert!(plugin_ids(&registry, "b64 hello").contains(&"hash-tools"));
        assert!(plugin_ids(&registry, "sha256 abc").contains(&"hash-tools"));
        assert!(plugin_ids(&registry, "md5 abc").contains(&"hash-tools"));
        assert!(plugin_ids(&registry, "sm3 abc").contains(&"hash-tools"));
        assert!(plugin_ids(&registry, "进程").contains(&"process-manager"));
        assert!(plugin_ids(&registry, "活动监视器").contains(&"process-manager"));
        assert!(plugin_ids(&registry, "内存占用").contains(&"process-manager"));
        assert!(!plugin_ids(&registry, "压缩").contains(&"archive-compress"));
        assert!(!plugin_ids(&registry, &digest).contains(&"hash-tools"));
        for id in plugin_ids(&registry, "hello world") {
            assert!(
                id != "hash-tools" && id != "archive-compress" && id != "process-manager",
                "{id}"
            );
        }

        let preserved = registry.grep_root();
        registry.set_active_context(None, vec![file.clone()]);
        assert_eq!(registry.grep_root(), preserved);
        assert!(plugin_ids(&registry, "压缩").contains(&"archive-compress"));
        assert!(plugin_ids(&registry, &digest).contains(&"hash-tools"));
        assert!(!plugin_ids(&registry, "hello world").contains(&"hash-tools"));

        registry.set_active_context(Some(workspace.path().to_path_buf()), vec![file]);
        assert_eq!(registry.grep_root(), workspace.path());
        assert!(plugin_ids(&registry, "压缩").contains(&"archive-compress"));

        registry.set_active_context(None, Vec::new());
        assert_eq!(registry.grep_root(), workspace.path());
        assert!(!plugin_ids(&registry, "压缩").contains(&"archive-compress"));
        assert!(!plugin_ids(&registry, &digest).contains(&"hash-tools"));
    }

    #[tokio::test]
    async fn global_queries_return_hash_archive_and_process_rows() {
        let dir = tempfile::tempdir().unwrap();
        let registry = BuiltinPluginRegistry::new(dir.path().to_path_buf());
        let file = dir.path().join("notes.txt");
        std::fs::write(&file, b"hello").unwrap();
        registry.set_active_context(Some(dir.path().to_path_buf()), vec![file]);

        let b64 = registry
            .query(ctx(None, "b64 hello"), CancellationToken::new())
            .await;
        assert!(b64.iter().any(|item| item.id.starts_with("hash-tools:")));
        let sha = registry
            .query(ctx(None, "sha256 abc"), CancellationToken::new())
            .await;
        assert!(sha.iter().any(|item| item.id.starts_with("hash-tools:")));
        let packed = registry
            .query(ctx(None, "压缩"), CancellationToken::new())
            .await;
        assert!(
            packed
                .iter()
                .any(|item| item.id.starts_with("archive-compress:"))
        );
        let procs = registry
            .query(ctx(None, "进程"), CancellationToken::new())
            .await;
        assert!(
            procs
                .iter()
                .any(|item| item.id.starts_with("process-manager:"))
        );

        let quiet = registry
            .query(ctx(None, "hello world"), CancellationToken::new())
            .await;
        assert!(quiet.iter().all(|item| {
            !item.id.starts_with("hash-tools:")
                && !item.id.starts_with("archive-compress:")
                && !item.id.starts_with("process-manager:")
        }));
    }

    #[test]
    fn new_plugins_register_context_and_global_routes() {
        let dir = tempfile::tempdir().unwrap();
        let registry = BuiltinPluginRegistry::new(dir.path().to_path_buf());
        let listed = registry.list_plugins();
        assert_eq!(listed.len(), 32);
        assert!(listed.iter().all(|plugin| plugin.enabled));
        assert_eq!(registry.static_triggers().len(), 32);

        let quiet = plugin_ids(&registry, "hello world");
        assert_eq!(quiet, ["os-system", "window-manager"]);
        assert!(plugin_ids(&registry, "#006cec").contains(&"color-converter"));
        let jwt = "eyJhbGciOiJub25lIiwidHlwIjoiSldUIn0.eyJzdWIiOiJzcGFyayJ9.";
        assert!(plugin_ids(&registry, jwt).contains(&"jwt-cert"));
        assert!(plugin_ids(&registry, "二维码").contains(&"qr-code"));
        assert!(plugin_ids(&registry, "docker").contains(&"docker-manager"));
        assert!(plugin_ids(&registry, "k8s").contains(&"k8s-manager"));
        assert!(plugin_ids(&registry, "ssh").contains(&"ssh-connect"));
        assert!(plugin_ids(&registry, "port 3000").contains(&"port-killer"));
        assert!(plugin_ids(&registry, "otp").contains(&"totp-vault"));
        assert!(plugin_ids(&registry, "扫码").contains(&"ocr-qr"));
        assert!(plugin_ids(&registry, "去追踪").contains(&"web-clipper"));

        let crate_trigger = registry.matching(&ctx(Some("crate"), "tokio"));
        assert_eq!(crate_trigger.len(), 1);
        assert_eq!(crate_trigger[0].meta().id, "crate-registry");
        let npm_trigger = registry.matching(&ctx(Some("npm"), "react"));
        assert_eq!(npm_trigger.len(), 1);
        assert_eq!(npm_trigger[0].meta().id, "npm-registry");
        assert!(plugin_ids(&registry, "crate tokio").contains(&"quicklinks"));
        assert!(!plugin_ids(&registry, "crate tokio").contains(&"crate-registry"));
        assert!(plugin_ids(&registry, "npm react").contains(&"quicklinks"));
        assert!(!plugin_ids(&registry, "npm react").contains(&"npm-registry"));

        let workspace = tempfile::tempdir().unwrap();
        let pdf = workspace.path().join("notes.pdf");
        let image = workspace.path().join("scan.png");
        let cert = workspace.path().join("ca.cer");
        std::fs::write(&pdf, b"%PDF").unwrap();
        std::fs::write(&image, b"png").unwrap();
        std::fs::write(&cert, b"cert").unwrap();
        assert!(!plugin_ids(&registry, "合并pdf").contains(&"pdf-tools"));
        assert!(!plugin_ids(&registry, "转扫描件").contains(&"image-tools"));
        assert!(!plugin_ids(&registry, "证书").contains(&"jwt-cert"));
        let preserved = registry.grep_root();
        registry.set_active_context(None, vec![pdf.clone(), image.clone(), cert.clone()]);
        assert_eq!(registry.grep_root(), preserved);
        assert!(plugin_ids(&registry, "合并pdf").contains(&"pdf-tools"));
        assert!(plugin_ids(&registry, "转扫描件").contains(&"image-tools"));
        assert!(plugin_ids(&registry, "证书").contains(&"jwt-cert"));
        registry.set_active_context(Some(workspace.path().to_path_buf()), vec![pdf]);
        assert_eq!(registry.grep_root(), workspace.path());

        assert!(!plugin_ids(&registry, "password").contains(&"bitwarden"));
        registry.set_active_browser_context(None, None);
        assert!(registry.browser_tabs.active_tab().is_none());
        registry.set_active_browser_context(
            Some("com.apple.Safari".to_owned()),
            Some(ActiveBrowserTab {
                browser_id: "safari".to_owned(),
                browser_name: "Safari".to_owned(),
                bundle_id: "com.apple.Safari".to_owned(),
                title: "Example".to_owned(),
                url: "https://example.com/a?utm_source=spark".to_owned(),
            }),
        );
        let tab = registry.browser_tabs.active_tab().unwrap();
        assert_eq!(tab.title, "Example");
        assert_eq!(tab.url, "https://example.com/a?utm_source=spark");
        assert!(plugin_ids(&registry, "password").contains(&"bitwarden"));
        assert!(plugin_ids(&registry, "去追踪").contains(&"web-clipper"));
        registry.set_active_browser_context(None, None);
        assert!(registry.browser_tabs.active_tab().is_none());
        assert!(!plugin_ids(&registry, "password").contains(&"bitwarden"));
    }
}
