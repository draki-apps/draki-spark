use draki_contract::{draki_actions, draki_model};

/// Toggleable core, built-in, or WASM plugin shown in Settings.
#[derive(Debug, Clone, Default)]
pub struct PluginDisplay {
    pub id: String,
    pub name: String,
    pub trigger: String,
    pub description: String,
    pub domains: String,
    pub category: String,
    pub enabled: bool,
}

/// Dedicated plugin global hotkey.
#[derive(Debug, Clone, Default)]
pub struct PluginHotkeyDisplay {
    pub plugin_id: String,
    pub label: String,
    pub trigger: String,
    pub shortcut: String,
    pub enabled: bool,
}

/// Browser whose bookmarks and history may be scanned.
#[derive(Debug, Clone, Default)]
pub struct BrowserSourceDisplay {
    pub id: String,
    pub name: String,
    pub enabled: bool,
}

/// Saved snippet shown in Settings.
#[derive(Debug, Clone, Default)]
pub struct SnippetDisplay {
    pub id: String,
    pub name: String,
    pub keywords: Vec<String>,
    pub keywords_text: String,
    pub body: String,
    pub body_preview: String,
}

/// VS Code, Cursor, Windsurf, or Neovim snippet directory.
#[derive(Debug, Clone, Default)]
pub struct SnippetSourceDisplay {
    pub id: String,
    pub label: String,
    pub path: String,
    pub file_count: usize,
}

/// Saved quicklink.
#[derive(Debug, Clone, Default)]
pub struct QuicklinkDisplay {
    pub id: String,
    pub name: String,
    pub keyword: String,
    pub url_template: String,
}

#[draki_model]
#[derive(Debug)]
pub struct State {
    pub theme_pref: String,
    pub locale_pref: String,
    pub effective_locale: String,
    pub vim_mode: bool,
    pub updater_status: String,
    pub updater_current_version: String,
    pub updater_available_version: String,
    pub updater_message: String,
    pub updater_notes: String,
    pub updater_progress: u32,
    pub active_hotkey: String,
    pub spotlight_conflict: bool,
    pub spotlight_disabled_by_spark: bool,
    pub hotkey_guidance: String,
    pub plugins: Vec<PluginDisplay>,
    pub plugin_count: usize,
    pub plugin_hotkeys: Vec<PluginHotkeyDisplay>,
    pub browser_sources: Vec<BrowserSourceDisplay>,
    pub github_token_saved: bool,
    pub snippets: Vec<SnippetDisplay>,
    pub snippet_count: usize,
    pub snippet_id: String,
    pub snippet_name: String,
    pub snippet_keywords: String,
    pub snippet_body: String,
    pub snippet_sources: Vec<SnippetSourceDisplay>,
    pub quicklinks: Vec<QuicklinkDisplay>,
    pub quicklink_count: usize,
    pub quicklink_id: String,
    pub quicklink_name: String,
    pub quicklink_keyword: String,
    pub quicklink_url: String,
    pub webdav_server_url: String,
    pub webdav_username: String,
    pub webdav_password: String,
    pub webdav_remote_path: String,
    pub webdav_auto_sync: bool,
    pub webdav_last_status: String,
    pub webdav_last_sync: String,
    pub status_toast: String,
}

impl Default for State {
    fn default() -> Self {
        Self {
            theme_pref: "system".to_string(),
            locale_pref: "system".to_string(),
            effective_locale: "en".to_string(),
            vim_mode: true,
            updater_status: "idle".to_string(),
            updater_current_version: env!("CARGO_PKG_VERSION").to_string(),
            updater_available_version: String::new(),
            updater_message: String::new(),
            updater_notes: String::new(),
            updater_progress: 0,
            active_hotkey: "Alt+Space".to_string(),
            spotlight_conflict: false,
            spotlight_disabled_by_spark: false,
            hotkey_guidance: String::new(),
            plugins: Vec::new(),
            plugin_count: 0,
            plugin_hotkeys: Vec::new(),
            browser_sources: Vec::new(),
            github_token_saved: false,
            snippets: Vec::new(),
            snippet_count: 0,
            snippet_id: String::new(),
            snippet_name: String::new(),
            snippet_keywords: String::new(),
            snippet_body: String::new(),
            snippet_sources: Vec::new(),
            quicklinks: Vec::new(),
            quicklink_count: 0,
            quicklink_id: String::new(),
            quicklink_name: String::new(),
            quicklink_keyword: String::new(),
            quicklink_url: String::new(),
            webdav_server_url: String::new(),
            webdav_username: String::new(),
            webdav_password: String::new(),
            webdav_remote_path: spark_core::webdav_sync::DEFAULT_REMOTE_PATH.to_string(),
            webdav_auto_sync: false,
            webdav_last_status: String::new(),
            webdav_last_sync: "Never".to_string(),
            status_toast: String::new(),
        }
    }
}

#[draki_actions]
impl State {
    #[draki(on_mount)]
    pub fn load_settings(&mut self) {
        self.reload_local();
        crate::runtime_bridge::apply_saved_theme();
    }

    pub fn close_settings(&mut self) {
        crate::runtime_bridge::close_settings();
    }

    pub fn set_theme_global(&mut self, pref: String) {
        self.theme_pref = crate::runtime_bridge::set_theme_global(&pref);
    }

    pub fn set_locale_pref(&mut self, pref: String) {
        match crate::runtime_bridge::save_locale_pref(&pref) {
            Ok((saved, effective)) => {
                self.locale_pref = saved;
                self.effective_locale = effective;
            }
            Err(err) => self.status_toast = format!("Could not save language: {err}"),
        }
    }

    pub fn toggle_vim_mode(&mut self) {
        self.vim_mode = !self.vim_mode;
        if let Err(err) = crate::runtime_bridge::save_vim_mode(self.vim_mode) {
            self.vim_mode = !self.vim_mode;
            self.status_toast = format!("Could not save Vim mode: {err}");
        }
    }

    #[draki(then = "apply_update_state")]
    pub fn check_for_updates(&mut self) -> crate::runtime_bridge::UpdateFuture {
        self.updater_status = "checking".to_string();
        self.updater_message = "Checking for updates…".to_string();
        crate::runtime_bridge::check_updates_async()
    }

    #[draki(then = "apply_update_state")]
    pub fn install_update(&mut self) -> crate::runtime_bridge::UpdateFuture {
        self.updater_status = "downloading".to_string();
        self.updater_message = "Downloading update".to_string();
        crate::runtime_bridge::install_update_async()
    }

    pub fn apply_update_state(&mut self, state: crate::updater::SparkUpdateState) {
        self.updater_status = state.status;
        self.updater_current_version = state.current_version;
        self.updater_available_version = state.available_version;
        self.updater_message = state.message;
        self.updater_notes = state.release_notes;
        self.updater_progress = u32::from(state.progress_percent);
    }

    #[draki(on_plugin_event = "spark-updater:state-changed")]
    pub fn on_updater_state(&mut self, payload: String) {
        if let Ok(state) = serde_json::from_str::<crate::updater::SparkUpdateState>(&payload) {
            self.apply_update_state(state);
        }
    }

    #[draki(on_plugin_event = "spark-host:locale-changed")]
    pub fn on_locale_changed(&mut self, payload: String) {
        let trimmed = payload.trim();
        if trimmed == "en" || trimmed == "zh-CN" {
            self.effective_locale = trimmed.to_string();
        } else {
            self.effective_locale = crate::runtime_bridge::effective_locale();
        }
        self.locale_pref = crate::runtime_bridge::load_locale_pref();
    }

    pub fn toggle_plugin(&mut self, plugin_id: String) {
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

    pub fn toggle_plugin_hotkey(&mut self, plugin_id: String) {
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

    pub fn open_keyboard_settings(&mut self) {
        match crate::runtime_bridge::open_keyboard_settings() {
            Ok(view) => self.apply_hotkey_view(view, "Opened Keyboard settings"),
            Err(err) => self.status_toast = format!("Could not open Keyboard settings: {err}"),
        }
    }

    pub fn disable_spotlight_and_bind_cmd_space(&mut self) {
        match crate::runtime_bridge::disable_spotlight_and_bind_cmd_space() {
            Ok(view) => self.apply_hotkey_view(view, "Cmd+Space saved. Restart Spark to bind it."),
            Err(err) => self.status_toast = format!("Could not disable Spotlight: {err}"),
        }
    }

    pub fn restore_spotlight_hotkey(&mut self) {
        match crate::runtime_bridge::restore_spotlight_hotkey() {
            Ok(view) => self.apply_hotkey_view(view, "Spotlight hotkey restored"),
            Err(err) => self.status_toast = format!("Could not restore Spotlight: {err}"),
        }
    }

    pub fn choose_custom_hotkey(&mut self, shortcut: String) {
        match crate::runtime_bridge::choose_custom_hotkey(&shortcut) {
            Ok(view) => self.apply_hotkey_view(
                view,
                &format!("Hotkey saved as {shortcut}. Restart Spark to bind it."),
            ),
            Err(err) => self.status_toast = format!("Hotkey not applied: {err}"),
        }
    }

    pub fn toggle_browser_source(&mut self, source_id: String) {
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

    pub fn save_github_token(&mut self, token: String) {
        let trimmed = token.trim();
        if trimmed.is_empty() {
            self.status_toast = "GitHub token is empty".to_string();
            return;
        }
        match crate::runtime_bridge::save_github_token(trimmed) {
            Ok(()) => {
                self.github_token_saved = true;
                self.status_toast = "GitHub token saved".to_string();
            }
            Err(err) => self.status_toast = format!("Could not save token: {err}"),
        }
    }

    #[draki(then = "note_reload")]
    pub fn reload_index(&mut self) -> crate::runtime_bridge::MessageFuture {
        self.status_toast = "Reloading apps…".to_string();
        crate::runtime_bridge::reload_index_async()
    }

    pub fn note_reload(&mut self, message: String) {
        self.status_toast = message;
    }

    pub fn set_snippet_name(&mut self, value: String) {
        self.snippet_name = value;
    }

    pub fn set_snippet_keywords(&mut self, value: String) {
        self.snippet_keywords = value;
    }

    pub fn set_snippet_body(&mut self, value: String) {
        self.snippet_body = value;
    }

    pub fn edit_snippet(&mut self, id: String) {
        let Some(snippet) = self.snippets.iter().find(|snippet| snippet.id == id) else {
            self.status_toast = format!("Snippet {id} was not found");
            return;
        };
        self.snippet_id = snippet.id.clone();
        self.snippet_name = snippet.name.clone();
        self.snippet_keywords = snippet.keywords_text.clone();
        self.snippet_body = snippet.body.clone();
    }

    pub fn clear_snippet_draft(&mut self) {
        self.snippet_id.clear();
        self.snippet_name.clear();
        self.snippet_keywords.clear();
        self.snippet_body.clear();
    }

    pub fn append_snippet_token(&mut self, token: String) {
        if token.is_empty() {
            return;
        }
        let needs_space = self
            .snippet_body
            .chars()
            .next_back()
            .is_some_and(|ch| !ch.is_whitespace());
        if needs_space {
            self.snippet_body.push(' ');
        }
        self.snippet_body.push_str(&token);
    }

    pub fn save_snippet(&mut self) {
        let name = self.snippet_name.trim().to_string();
        let body = self.snippet_body.trim().to_string();
        if name.is_empty() || body.is_empty() {
            self.status_toast = "Snippet name and body are required".to_string();
            return;
        }
        let id = {
            let trimmed = self.snippet_id.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed.to_string())
            }
        };
        let keywords = parse_snippet_keywords(&self.snippet_keywords);
        match crate::runtime_bridge::save_snippet(id, name, keywords, body) {
            Ok(entries) => self.finish_snippet_save(entries),
            Err(err) => self.status_toast = format!("Could not save snippet: {err}"),
        }
    }

    pub fn delete_snippet(&mut self, id: String) {
        match crate::runtime_bridge::delete_snippet(&id) {
            Ok(entries) => self.finish_snippet_delete(&id, entries),
            Err(err) => self.status_toast = format!("Could not delete snippet: {err}"),
        }
    }

    pub fn open_snippets_file(&mut self) {
        match crate::runtime_bridge::open_snippets_file() {
            Ok(()) => self.status_toast = "Opened snippets.json".to_string(),
            Err(err) => self.status_toast = format!("Could not open snippets.json: {err}"),
        }
    }

    pub fn import_snippet_source(&mut self, path: String) {
        match crate::runtime_bridge::import_vscode_snippets(std::path::Path::new(&path)) {
            Ok(report) => {
                self.replace_snippets(crate::runtime_bridge::list_snippets());
                self.status_toast = format!(
                    "Imported {}, updated {}, skipped {}",
                    report.imported, report.updated, report.skipped
                );
            }
            Err(err) => self.status_toast = format!("Could not import snippets: {err}"),
        }
    }

    pub fn open_snippet_source(&mut self, path: String) {
        match crate::runtime_bridge::open_config_path(std::path::Path::new(&path)) {
            Ok(()) => self.status_toast = "Opened snippet source".to_string(),
            Err(err) => self.status_toast = format!("Could not open snippet source: {err}"),
        }
    }

    pub fn set_quicklink_name(&mut self, value: String) {
        self.quicklink_name = value;
    }

    pub fn set_quicklink_keyword(&mut self, value: String) {
        self.quicklink_keyword = value;
    }

    pub fn set_quicklink_url(&mut self, value: String) {
        self.quicklink_url = value;
    }

    pub fn edit_quicklink(&mut self, id: String) {
        let Some(link) = self.quicklinks.iter().find(|link| link.id == id) else {
            self.status_toast = format!("Quicklink {id} was not found");
            return;
        };
        self.quicklink_id = link.id.clone();
        self.quicklink_name = link.name.clone();
        self.quicklink_keyword = link.keyword.clone();
        self.quicklink_url = link.url_template.clone();
    }

    pub fn clear_quicklink_draft(&mut self) {
        self.quicklink_id.clear();
        self.quicklink_name.clear();
        self.quicklink_keyword.clear();
        self.quicklink_url.clear();
    }

    pub fn append_quicklink_token(&mut self, token: String) {
        self.quicklink_url.push_str(&token);
    }

    pub fn save_quicklink(&mut self) {
        let name = self.quicklink_name.trim().to_string();
        let keyword = self.quicklink_keyword.trim().to_string();
        let url = self.quicklink_url.trim().to_string();
        if name.is_empty() || keyword.is_empty() || url.is_empty() {
            self.status_toast = "Quicklink name, keyword, and URL are required".to_string();
            return;
        }
        let id = {
            let trimmed = self.quicklink_id.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed.to_string())
            }
        };
        match crate::runtime_bridge::save_quicklink(id, name, keyword, url) {
            Ok(entries) => {
                self.quicklinks = map_quicklinks(entries);
                self.quicklink_count = self.quicklinks.len();
                self.clear_quicklink_draft();
                self.status_toast = "Quicklink saved".to_string();
            }
            Err(err) => self.status_toast = format!("Could not save quicklink: {err}"),
        }
    }

    pub fn delete_quicklink(&mut self, id: String) {
        match crate::runtime_bridge::delete_quicklink(&id) {
            Ok(entries) => {
                self.quicklinks = map_quicklinks(entries);
                self.quicklink_count = self.quicklinks.len();
                if self.quicklink_id == id {
                    self.clear_quicklink_draft();
                }
                self.status_toast = "Quicklink deleted".to_string();
            }
            Err(err) => self.status_toast = format!("Could not delete quicklink: {err}"),
        }
    }

    pub fn open_quicklinks_file(&mut self) {
        match crate::runtime_bridge::open_quicklinks_file() {
            Ok(()) => self.status_toast = "Opened quicklinks.json".to_string(),
            Err(err) => self.status_toast = format!("Could not open quicklinks.json: {err}"),
        }
    }

    pub fn set_webdav_server_url(&mut self, value: String) {
        self.webdav_server_url = value;
    }

    pub fn set_webdav_username(&mut self, value: String) {
        self.webdav_username = value;
    }

    pub fn set_webdav_password(&mut self, value: String) {
        self.webdav_password = value;
    }

    pub fn set_webdav_remote_path(&mut self, value: String) {
        self.webdav_remote_path = value;
    }

    pub fn toggle_webdav_auto_sync(&mut self) {
        self.webdav_auto_sync = !self.webdav_auto_sync;
    }

    pub fn save_webdav(&mut self) {
        match self.persist_webdav() {
            Ok(()) => self.status_toast = "WebDAV settings saved".to_string(),
            Err(err) => self.status_toast = format!("Could not save WebDAV settings: {err}"),
        }
    }

    #[draki(then = "apply_webdav")]
    pub fn test_webdav(&mut self) -> crate::runtime_bridge::WebDavFuture {
        self.webdav_future(
            "Testing connection…",
            crate::runtime_bridge::webdav_test_async,
        )
    }

    #[draki(then = "apply_webdav")]
    pub fn push_webdav(&mut self) -> crate::runtime_bridge::WebDavFuture {
        self.webdav_future(
            "Pushing configuration…",
            crate::runtime_bridge::webdav_push_async,
        )
    }

    #[draki(then = "apply_webdav")]
    pub fn pull_webdav(&mut self) -> crate::runtime_bridge::WebDavFuture {
        self.webdav_future(
            "Pulling configuration…",
            crate::runtime_bridge::webdav_pull_async,
        )
    }

    pub fn apply_webdav(&mut self, feedback: crate::runtime_bridge::WebDavFeedback) {
        let message = feedback.message.clone();
        let ok = feedback.ok;
        self.apply_webdav_view(feedback.config);
        if !message.is_empty() {
            self.status_toast = message.clone();
        }
        if ok {
            self.reload_local();
            if !message.is_empty() {
                self.status_toast = message;
            }
        }
    }

    fn webdav_future(
        &mut self,
        pending: &str,
        run: fn() -> crate::runtime_bridge::WebDavFuture,
    ) -> crate::runtime_bridge::WebDavFuture {
        if let Err(err) = self.persist_webdav() {
            let message = format!("Could not save WebDAV settings: {err}");
            self.status_toast = message.clone();
            return Box::pin(async move {
                crate::runtime_bridge::WebDavFeedback {
                    ok: false,
                    message,
                    config: crate::runtime_bridge::load_webdav_config(),
                }
            });
        }
        self.status_toast = pending.to_string();
        run()
    }

    fn persist_webdav(&mut self) -> anyhow::Result<()> {
        let view =
            crate::runtime_bridge::save_webdav_config(&crate::runtime_bridge::WebDavDraft {
                server_url: self.webdav_server_url.clone(),
                username: self.webdav_username.clone(),
                password: self.webdav_password.clone(),
                remote_path: self.webdav_remote_path.clone(),
                auto_sync: self.webdav_auto_sync,
            })?;
        self.apply_webdav_view(view);
        Ok(())
    }

    fn apply_webdav_view(&mut self, view: crate::runtime_bridge::WebDavView) {
        self.webdav_server_url = view.server_url;
        self.webdav_username = view.username;
        self.webdav_password = view.password;
        self.webdav_remote_path = view.remote_path;
        self.webdav_auto_sync = view.auto_sync;
        self.webdav_last_status = view.last_sync_status;
        self.webdav_last_sync = view.last_sync_label;
    }

    fn reload_local(&mut self) {
        self.theme_pref = crate::runtime_bridge::load_theme_pref();
        self.locale_pref = crate::runtime_bridge::load_locale_pref();
        self.effective_locale = crate::runtime_bridge::effective_locale();
        self.vim_mode = crate::runtime_bridge::load_vim_mode();
        self.apply_update_state(crate::runtime_bridge::updater_snapshot());
        let hotkey = crate::runtime_bridge::current_hotkey_view();
        self.apply_hotkey_view(hotkey, "");
        self.plugins = map_plugins(crate::runtime_bridge::list_plugins());
        self.plugin_count = self.plugins.len();
        self.plugin_hotkeys = map_hotkeys(crate::runtime_bridge::list_plugin_hotkeys());
        self.browser_sources = map_browser_sources(crate::runtime_bridge::list_browser_sources());
        self.github_token_saved = crate::runtime_bridge::github_token_saved();
        self.replace_snippets(crate::runtime_bridge::list_snippets());
        self.snippet_sources = crate::runtime_bridge::discover_vscode_snippet_sources()
            .into_iter()
            .map(|source| SnippetSourceDisplay {
                id: source.id,
                label: source.label,
                path: source.path,
                file_count: source.file_count,
            })
            .collect();
        self.quicklinks = map_quicklinks(crate::runtime_bridge::list_quicklinks());
        self.quicklink_count = self.quicklinks.len();
        self.apply_webdav_view(crate::runtime_bridge::load_webdav_config());
    }

    fn apply_hotkey_view(&mut self, view: crate::runtime_bridge::HotkeyView, toast: &str) {
        self.active_hotkey = view.active_hotkey;
        self.spotlight_conflict = view.spotlight_conflict;
        self.spotlight_disabled_by_spark = view.spotlight_disabled_by_spark;
        self.hotkey_guidance = view.hotkey_guidance;
        if !(!toast.is_empty()) {
            return;
        }
        self.status_toast = toast.to_string();
    }

    fn finish_snippet_save(&mut self, entries: Vec<crate::runtime_bridge::SnippetCard>) {
        self.replace_snippets(entries);
        self.clear_snippet_draft();
        self.status_toast = "Snippet saved".to_string();
    }

    fn finish_snippet_delete(
        &mut self,
        id: &str,
        entries: Vec<crate::runtime_bridge::SnippetCard>,
    ) {
        self.replace_snippets(entries);
        if self.snippet_id == id {
            self.clear_snippet_draft();
        }
        self.status_toast = "Snippet deleted".to_string();
    }

    fn replace_snippets(&mut self, entries: Vec<crate::runtime_bridge::SnippetCard>) {
        self.snippets = map_snippets(entries);
        self.snippet_count = self.snippets.len();
    }
}

fn map_plugins(plugins: Vec<crate::runtime_bridge::PluginCard>) -> Vec<PluginDisplay> {
    plugins
        .into_iter()
        .map(|plugin| PluginDisplay {
            id: plugin.id,
            name: plugin.name,
            trigger: plugin.trigger,
            description: plugin.description,
            domains: plugin.domains,
            category: plugin.category,
            enabled: plugin.enabled,
        })
        .collect()
}

fn map_browser_sources(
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

fn map_snippets(snippets: Vec<crate::runtime_bridge::SnippetCard>) -> Vec<SnippetDisplay> {
    snippets
        .into_iter()
        .map(|snippet| {
            let keywords_text = snippet.keywords.join(", ");
            let body_preview = snippet_body_preview(&snippet.body);
            SnippetDisplay {
                id: snippet.id,
                name: snippet.name,
                keywords: snippet.keywords,
                keywords_text,
                body: snippet.body,
                body_preview,
            }
        })
        .collect()
}

fn map_quicklinks(links: Vec<crate::runtime_bridge::QuicklinkCard>) -> Vec<QuicklinkDisplay> {
    links
        .into_iter()
        .map(|link| QuicklinkDisplay {
            id: link.id,
            name: link.name,
            keyword: link.keyword,
            url_template: link.url_template,
        })
        .collect()
}

fn map_hotkeys(hotkeys: Vec<crate::runtime_bridge::PluginHotkeyCard>) -> Vec<PluginHotkeyDisplay> {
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

fn snippet_body_preview(body: &str) -> String {
    let mut preview = String::new();
    let mut pending_space = false;
    for ch in body.chars() {
        if ch.is_whitespace() {
            pending_space = !preview.is_empty();
            continue;
        }
        if pending_space {
            preview.push(' ');
            pending_space = false;
        }
        preview.push(ch);
        if preview.chars().count() >= 160 {
            preview.push('…');
            break;
        }
    }
    preview
}

fn parse_snippet_keywords(text: &str) -> Vec<String> {
    let mut keywords = Vec::new();
    for part in text.split(',') {
        let keyword = part.trim();
        if keyword.is_empty()
            || keywords
                .iter()
                .any(|existing: &String| existing.eq_ignore_ascii_case(keyword))
        {
            continue;
        }
        keywords.push(keyword.to_string());
    }
    keywords
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snippet_editor_refills_appends_and_clears() {
        let mut state = State {
            snippets: vec![SnippetDisplay {
                id: "daily".to_string(),
                name: "Daily Standup".to_string(),
                keywords: vec!["standup".to_string(), "daily".to_string()],
                keywords_text: "standup, daily".to_string(),
                body: "Date: {date}\n- Today:".to_string(),
                body_preview: "Date: {date} - Today:".to_string(),
            }],
            snippet_count: 1,
            ..State::default()
        };
        state.edit_snippet("missing".to_string());
        assert!(state.status_toast.contains("not found"));
        state.edit_snippet("daily".to_string());
        assert_eq!(state.snippet_id, "daily");
        assert_eq!(state.snippet_name, "Daily Standup");
        assert_eq!(state.snippet_keywords, "standup, daily");
        assert_eq!(state.snippet_body, "Date: {date}\n- Today:");
        state.append_snippet_token("{clipboard}".to_string());
        assert!(state.snippet_body.ends_with(" {clipboard}"));
        state.clear_snippet_draft();
        assert!(state.snippet_id.is_empty());
        assert!(state.snippet_name.is_empty());
        assert!(state.snippet_keywords.is_empty());
        assert!(state.snippet_body.is_empty());
    }

    #[test]
    fn snippet_save_refreshes_the_list_and_clears_the_draft() {
        let mut state = State {
            snippet_name: "  ".to_string(),
            snippet_body: "body".to_string(),
            ..State::default()
        };
        state.save_snippet();
        assert_eq!(state.status_toast, "Snippet name and body are required");

        state.snippet_id = "daily".to_string();
        state.snippet_name = "Daily Standup".to_string();
        state.snippet_keywords = "standup, daily, standup".to_string();
        state.snippet_body = "Date: {date}\n- Today:".to_string();
        state.finish_snippet_save(vec![crate::runtime_bridge::SnippetCard {
            id: "daily".to_string(),
            name: "Daily Standup".to_string(),
            keywords: parse_snippet_keywords("standup, daily, standup"),
            body: "Date: {date}\n- Today:".to_string(),
        }]);
        assert!(state.snippet_id.is_empty());
        assert!(state.snippet_body.is_empty());
        assert_eq!(state.snippets.len(), 1);
        assert_eq!(state.snippet_count, 1);
        assert_eq!(state.snippets[0].keywords_text, "standup, daily");
        assert_eq!(state.snippets[0].body_preview, "Date: {date} - Today:");
        assert_eq!(state.status_toast, "Snippet saved");

        state.edit_snippet("daily".to_string());
        state.finish_snippet_delete("daily", Vec::new());
        assert!(state.snippets.is_empty());
        assert_eq!(state.snippet_count, 0);
        assert!(state.snippet_id.is_empty());
        assert_eq!(state.status_toast, "Snippet deleted");
    }

    #[test]
    fn browser_source_cards_keep_their_enabled_flag() {
        let mapped = map_browser_sources(vec![
            crate::runtime_bridge::BrowserSourceCard {
                id: "chrome".to_string(),
                name: "Chrome".to_string(),
                enabled: true,
            },
            crate::runtime_bridge::BrowserSourceCard {
                id: "edge".to_string(),
                name: "Edge".to_string(),
                enabled: false,
            },
        ]);
        assert!(mapped[0].enabled);
        assert!(!mapped[1].enabled);
        let state = State {
            browser_sources: mapped,
            ..State::default()
        };
        let next = state
            .browser_sources
            .iter()
            .find(|source| source.id == "edge")
            .map(|source| !source.enabled);
        assert_eq!(next, Some(true));
    }

    #[test]
    fn quicklink_draft_appends_query_tokens_and_rejects_blanks() {
        let mut state = State::default();
        state.save_quicklink();
        assert_eq!(
            state.status_toast,
            "Quicklink name, keyword, and URL are required"
        );
        state.quicklink_name = "Crates".to_string();
        state.quicklink_keyword = "crate".to_string();
        state.quicklink_url = "https://crates.io/search?q=".to_string();
        state.append_quicklink_token("{query}".to_string());
        assert!(state.quicklink_url.ends_with("{query}"));
        state.append_quicklink_token("{raw_query}".to_string());
        assert!(state.quicklink_url.contains("{raw_query}"));
    }

    #[test]
    fn updater_event_fills_the_download_card() {
        let mut state = State::default();
        state.on_updater_state(
            r#"{"status":"downloading","current_version":"0.1.0","available_version":"0.2.0","release_notes":"Faster search","progress_percent":40,"downloaded_bytes":4,"total_bytes":10,"message":"Downloading update","used_differential":false}"#
                .to_string(),
        );
        assert_eq!(state.updater_status, "downloading");
        assert_eq!(state.updater_available_version, "0.2.0");
        assert_eq!(state.updater_progress, 40);
        assert_eq!(state.updater_notes, "Faster search");
    }

    #[test]
    fn locale_event_switches_between_english_and_chinese() {
        let _guard = crate::runtime_bridge::launcher_test_guard();
        let mut state = State::default();
        state.on_locale_changed("zh-CN".to_string());
        assert_eq!(state.effective_locale, "zh-CN");
        state.on_locale_changed("en".to_string());
        assert_eq!(state.effective_locale, "en");
    }
}
