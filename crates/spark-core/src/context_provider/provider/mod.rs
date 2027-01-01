use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};

pub(super) const FINDER_ID: &str = "finder";
pub(super) const TERMINAL_ID: &str = "terminal";
pub(super) const EDITOR_ID: &str = "editor";
pub(super) const FILE_MANAGER_ID: &str = "file-manager";

/// Frontmost application the registry matches against.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FrontmostAppRef {
    pub pid: Option<i32>,
    pub bundle_id: Option<String>,
    pub name: Option<String>,
}

/// Standardized directory and selection exported by every provider.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActiveContext {
    pub provider_id: String,
    pub source_app: String,
    pub source_bundle_id: String,
    pub source_pid: Option<i32>,
    pub active_dir: Option<PathBuf>,
    pub selected_files: Vec<PathBuf>,
}

impl ActiveContext {
    /// First selected path, when the user selected anything.
    pub fn primary_selected(&self) -> Option<&Path> {
        self.selected_files.first().map(PathBuf::as_path)
    }

    /// `active_dir`, or the parent of [`Self::primary_selected`] when the directory
    /// was not filled in explicitly.
    pub fn effective_dir(&self) -> Option<PathBuf> {
        if let Some(directory) = &self.active_dir {
            return Some(directory.clone());
        }
        self.primary_selected()
            .and_then(super::paths::parent_directory)
    }

    /// True when both the directory and the selection are absent.
    pub fn is_empty(&self) -> bool {
        self.active_dir.is_none() && self.selected_files.is_empty()
    }
}

/// One strategy for turning a frontmost app into an [`ActiveContext`].
pub trait ContextProvider: Send + Sync {
    fn id(&self) -> &'static str;
    fn matches(&self, app: &FrontmostAppRef) -> bool;
    fn probe(&self, app: &FrontmostAppRef) -> Option<ActiveContext>;
}

/// Ordered list of providers. The most recently registered provider is tried first.
#[derive(Default)]
pub struct ContextProviderRegistry {
    providers: Vec<Arc<dyn ContextProvider>>,
}

impl ContextProviderRegistry {
    /// Finder, then terminals, editors, and third-party file managers.
    ///
    /// Registration is highest-priority-last internally, so this list is probed in
    /// the order Finder, Terminal, Editor, file manager. A later [`Self::register`]
    /// call is tried before any built-in.
    pub fn with_defaults() -> Self {
        let mut registry = Self::default();
        registry.register(Arc::new(ThirdPartyFileManagerProvider));
        registry.register(Arc::new(EditorProvider));
        registry.register(Arc::new(TerminalProvider));
        registry.register(Arc::new(FinderProvider));
        registry
    }

    /// Inserts a provider at the front of the probe order.
    pub fn register(&mut self, provider: Arc<dyn ContextProvider>) {
        self.providers.insert(0, provider);
    }

    /// Id of the highest-priority provider that claims `app`.
    pub fn matching_provider_id(&self, app: &FrontmostAppRef) -> Option<&'static str> {
        if let Some(matched) = self.best_match(app).map(|provider| provider.id()) {
            return Some(matched);
        }
        if let Some(fixture) = crate::bdd_fixture::active()
            && let Some(ctx) = fixture.active_context()
            && !ctx.is_empty()
        {
            return Some("bdd-fixture");
        }
        None
    }

    /// Probes the highest-priority matching provider. A match that returns `None`
    /// does not fall through, so a more specific provider can intentionally abstain.
    pub fn probe(&self, app: &FrontmostAppRef) -> Option<ActiveContext> {
        if let Some(fixture) = crate::bdd_fixture::active()
            && let Some(ctx) = fixture.active_context()
        {
            return Some(ctx);
        }
        self.best_match(app)
            .and_then(|provider| provider.probe(app))
    }

    /// Runs [`Self::probe`] on a blocking thread and gives up after `timeout`.
    ///
    /// The UI stays responsive: on timeout the returned future completes with
    /// `None` even if the worker is still unwinding the platform call.
    pub async fn probe_async(
        self: Arc<Self>,
        app: FrontmostAppRef,
        timeout: Duration,
    ) -> Option<ActiveContext> {
        if let Some(fixture) = crate::bdd_fixture::active()
            && let Some(ctx) = fixture.active_context()
        {
            return Some(ctx);
        }
        let (sender, receiver) = tokio::sync::oneshot::channel();
        let registry = Arc::clone(&self);
        let worker = tokio::task::spawn_blocking(move || {
            let result = registry.probe(&app);
            let _ = sender.send(result);
        });
        match tokio::time::timeout(timeout, receiver).await {
            Ok(Ok(result)) => result,
            _ => {
                worker.abort();
                None
            }
        }
    }

    fn best_match(&self, app: &FrontmostAppRef) -> Option<&Arc<dyn ContextProvider>> {
        self.providers.iter().find(|provider| provider.matches(app))
    }
}

/// Reads the Finder selection, front window, and Desktop fallback.
#[derive(Debug, Default, Clone, Copy)]
pub struct FinderProvider;

impl ContextProvider for FinderProvider {
    fn id(&self) -> &'static str {
        FINDER_ID
    }

    fn matches(&self, app: &FrontmostAppRef) -> bool {
        super::rules::app_matches(app, super::rules::FINDER_RULE)
    }

    fn probe(&self, app: &FrontmostAppRef) -> Option<ActiveContext> {
        if !self.matches(app) {
            return None;
        }
        let output = super::platform::run_osascript(
            super::finder::FINDER_SCRIPT,
            super::platform::APPLESCRIPT_TIMEOUT,
        )?;
        super::finder::finder_context_from_output(&output, app, Path::exists, Path::is_dir)
    }
}

/// Reads the active shell cwd for common macOS and Linux terminals.
#[derive(Debug, Default, Clone, Copy)]
pub struct TerminalProvider;

impl ContextProvider for TerminalProvider {
    fn id(&self) -> &'static str {
        TERMINAL_ID
    }

    fn matches(&self, app: &FrontmostAppRef) -> bool {
        super::rules::app_matches(app, super::rules::TERMINAL_RULE)
    }

    fn probe(&self, app: &FrontmostAppRef) -> Option<ActiveContext> {
        if !self.matches(app) {
            return None;
        }
        let cwd = if let Some(script) = super::terminal::front_tab_script(app) {
            super::terminal::cwd_from_tty_script(script)
                .or_else(|| app.pid.and_then(super::terminal::cwd_from_process_tree))
        } else {
            app.pid.and_then(super::terminal::cwd_from_process_tree)
        }?;
        Some(super::paths::make_context(
            self.id(),
            app,
            Some(cwd),
            Vec::new(),
        ))
    }
}

/// Reads `AXDocument` on the focused editor window when Accessibility is already trusted.
#[derive(Debug, Default, Clone, Copy)]
pub struct EditorProvider;

impl ContextProvider for EditorProvider {
    fn id(&self) -> &'static str {
        EDITOR_ID
    }

    fn matches(&self, app: &FrontmostAppRef) -> bool {
        super::rules::app_matches(app, super::rules::EDITOR_RULE)
    }

    fn probe(&self, app: &FrontmostAppRef) -> Option<ActiveContext> {
        super::paths::probe_ax_document(self, app)
    }
}

/// Path Finder, ForkLift, QSpace, and Commander One via `AXDocument` when trusted.
#[derive(Debug, Default, Clone, Copy)]
pub struct ThirdPartyFileManagerProvider;

impl ContextProvider for ThirdPartyFileManagerProvider {
    fn id(&self) -> &'static str {
        FILE_MANAGER_ID
    }

    fn matches(&self, app: &FrontmostAppRef) -> bool {
        super::rules::app_matches(app, super::rules::FILE_MANAGER_RULE)
    }

    fn probe(&self, app: &FrontmostAppRef) -> Option<ActiveContext> {
        super::paths::probe_ax_document(self, app)
    }
}

#[cfg(test)]
mod registry_tests;
