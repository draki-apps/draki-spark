//! Toggleable first-party plugins for the Draki Spark launcher.
//!
//! Every capability is an independent plugin. Disabled plugins are omitted from
//! trigger metadata and perform no I/O.

mod archive_compress;
mod bitwarden;
mod bookmarks;
mod browser_config;
mod browser_history;
mod browser_tabs;
mod case_converter;
mod color_picker;
mod docker_manager;
mod editor_projects;
mod hash_tools;
mod image_tools;
mod jwt_cert;
mod k8s_manager;
mod kill_process;
mod live_grep;
mod macos_ax;
mod menu_bar;
mod ocr_qr;
mod os_system;
mod pdf_tools;
mod pkg_registry;
mod port_killer;
mod process_manager;
mod qr_code;
mod quicklinks;
mod registry;
mod snippets;
mod sqlite_io;
mod ssh_connect;
mod tailscale;
mod totp_vault;
mod web_clipper;
mod window_manager;
mod window_switcher;

pub use browser_config::BrowserSourceCard;
pub use browser_tabs::{
    ActiveBrowserTab, BrowserTab, is_supported_browser, probe_active_tab_for_app,
};
pub use hash_tools::HashThresholdConfig;
pub use os_system::direct_action_restarts_ui;
pub use quicklinks::QuicklinkEntry;
pub use registry::{BuiltinPluginRegistry, PluginToggleInfo};
pub use snippets::{
    SnippetEntry, SnippetImportReport, SnippetImportSource, SnippetPlaceholder,
    discover_vscode_snippet_sources, has_snippet_placeholders, parse_snippet_placeholders,
    parse_vscode_snippets_jsonc, render_snippet_with_values,
};

pub(crate) mod util {
    use std::future::Future;
    use std::path::{Path, PathBuf};
    use std::pin::Pin;
    use std::sync::{Mutex, MutexGuard};
    use std::time::{Duration, Instant};

    use anyhow::Context;
    use nucleo_matcher::pattern::{CaseMatching, Normalization, Pattern};
    use nucleo_matcher::{Config, Matcher, Utf32Str};
    use spark_core::{
        ItemAction, ItemControl, ItemKind, NamedAction, PluginActionOutcome, QueryContext,
        SearchItem,
    };
    use tokio_util::sync::CancellationToken;

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub(crate) struct PluginMeta {
        pub id: &'static str,
        pub name: &'static str,
        pub description: &'static str,
        pub trigger: &'static str,
        pub icon_key: &'static str,
        pub accent_hex: &'static str,
        pub category: &'static str,
        pub placeholder: &'static str,
        pub debounce_ms: u64,
    }

    pub(crate) trait BuiltinPlugin: Send + Sync {
        fn meta(&self) -> &'static PluginMeta;

        fn query<'a>(
            &'a self,
            ctx: &'a QueryContext,
            cancel: &'a CancellationToken,
        ) -> Pin<Box<dyn Future<Output = Vec<SearchItem>> + Send + 'a>>;

        fn execute<'a>(
            &'a self,
            action_id: &'a str,
            payload: &'a str,
            cancel: &'a CancellationToken,
        ) -> Pin<Box<dyn Future<Output = anyhow::Result<PluginActionOutcome>> + Send + 'a>>;
    }

    pub(crate) fn box_future<'a, T, F>(future: F) -> Pin<Box<dyn Future<Output = T> + Send + 'a>>
    where
        F: Future<Output = T> + Send + 'a,
    {
        Box::pin(future)
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub(crate) enum HostOs {
        Macos,
        Linux,
        Windows,
    }

    pub(crate) fn host_os() -> HostOs {
        if cfg!(target_os = "macos") {
            HostOs::Macos
        } else if cfg!(target_os = "windows") {
            HostOs::Windows
        } else {
            HostOs::Linux
        }
    }

    pub(crate) fn effective_limit(limit: usize) -> usize {
        if limit == 0 { 50 } else { limit }
    }

    pub(crate) fn normalized_trigger(ctx: &QueryContext) -> Option<&str> {
        ctx.trigger
            .as_deref()
            .map(str::trim)
            .filter(|trigger| !trigger.is_empty())
    }

    /// When a keyword trigger is active, only the text after the trigger is searchable.
    pub(crate) fn search_text(ctx: &QueryContext) -> &str {
        if normalized_trigger(ctx).is_some() {
            ctx.terms.trim()
        } else {
            let terms = ctx.terms.trim();
            if terms.is_empty() {
                ctx.raw_query.trim()
            } else {
                terms
            }
        }
    }

    pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
        mutex.lock().expect("builtin plugin mutex poisoned")
    }

    pub(crate) struct Cache<T> {
        ttl: Duration,
        inner: Mutex<Option<(Instant, T)>>,
    }

    impl<T> Cache<T> {
        pub(crate) fn new(ttl: Duration) -> Self {
            Self {
                ttl,
                inner: Mutex::new(None),
            }
        }

        pub(crate) fn clear(&self) {
            *lock(&self.inner) = None;
        }
    }

    impl<T: Clone> Cache<T> {
        pub(crate) fn get(&self) -> Option<T> {
            let guard = lock(&self.inner);
            let (stored, value) = guard.as_ref()?;
            if stored.elapsed() < self.ttl {
                Some(value.clone())
            } else {
                None
            }
        }

        pub(crate) fn set(&self, value: T) {
            *lock(&self.inner) = Some((Instant::now(), value));
        }
    }

    pub(crate) struct Scorer {
        matcher: Matcher,
        pattern: Pattern,
        needle: String,
        empty: bool,
    }

    impl Scorer {
        pub(crate) fn new(query: &str) -> Self {
            let trimmed = query.trim();
            let empty = trimmed.is_empty();
            Self {
                matcher: Matcher::new(Config::DEFAULT),
                pattern: Pattern::parse(trimmed, CaseMatching::Smart, Normalization::Smart),
                needle: trimmed.to_ascii_lowercase(),
                empty,
            }
        }

        pub(crate) fn score(&mut self, fields: &[&str]) -> Option<i64> {
            if self.empty {
                return Some(1);
            }
            let mut best: Option<u32> = None;
            let mut buf = Vec::new();
            for field in fields {
                let field = field.trim();
                if field.is_empty() {
                    continue;
                }
                buf.clear();
                let haystack = Utf32Str::new(field, &mut buf);
                if let Some(score) = self.pattern.score(haystack, &mut self.matcher) {
                    best = Some(best.map_or(score, |current| current.max(score)));
                } else if field.to_ascii_lowercase().contains(&self.needle) {
                    best = Some(best.map_or(50, |current| current.max(50)));
                }
            }
            best.map(i64::from)
        }
    }

    pub(crate) fn sort_items(items: &mut [SearchItem]) {
        items.sort_by(|left, right| {
            right
                .score
                .cmp(&left.score)
                .then_with(|| {
                    left.title
                        .to_ascii_lowercase()
                        .cmp(&right.title.to_ascii_lowercase())
                })
                .then_with(|| left.id.cmp(&right.id))
        });
    }

    pub(crate) fn finalize(mut items: Vec<SearchItem>, limit: usize) -> Vec<SearchItem> {
        sort_items(&mut items);
        items.truncate(effective_limit(limit));
        items
    }

    pub(crate) fn named(id: &str, label: &str, shortcut: &str, action: ItemAction) -> NamedAction {
        NamedAction::new(id, label, shortcut, action)
    }

    pub(crate) fn named_with_icon(
        id: &str,
        label: &str,
        shortcut: &str,
        icon_key: &str,
        action: ItemAction,
    ) -> NamedAction {
        named(id, label, shortcut, action).with_icon(icon_key)
    }

    pub(crate) struct ItemDraft {
        pub id: String,
        pub title: String,
        pub subtitle: String,
        pub kind: ItemKind,
        pub icon_key: String,
        pub path: Option<String>,
        pub preview_text: Option<String>,
        pub badge: Option<String>,
        pub score: i64,
        pub primary: ItemAction,
        pub secondary: Vec<NamedAction>,
    }

    pub(crate) fn draft_item(draft: ItemDraft) -> SearchItem {
        draft_item_with_control(draft, None)
    }

    pub(crate) fn draft_item_with_control(
        draft: ItemDraft,
        control: Option<ItemControl>,
    ) -> SearchItem {
        SearchItem {
            id: draft.id,
            title: draft.title,
            subtitle: draft.subtitle,
            kind: draft.kind,
            icon_key: draft.icon_key,
            path: draft.path,
            preview_text: draft.preview_text,
            badge: draft.badge,
            autocomplete: None,
            score: draft.score,
            primary_action: draft.primary,
            secondary_actions: draft.secondary,
            control,
        }
    }

    pub(crate) fn truncate_chars(text: &str, max_chars: usize) -> String {
        let count = text.chars().count();
        if count <= max_chars {
            return text.to_owned();
        }
        let keep = max_chars.saturating_sub(1);
        let mut shortened: String = text.chars().take(keep).collect();
        shortened.push('…');
        shortened
    }

    pub(crate) fn write_atomic(path: &Path, bytes: &[u8]) -> anyhow::Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let file_name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| "spark-write".to_owned());
        let tmp_path = path.with_file_name(format!("{file_name}.tmp"));
        std::fs::write(&tmp_path, bytes)
            .with_context(|| format!("write {}", tmp_path.display()))?;
        if let Err(err) = std::fs::rename(&tmp_path, path) {
            let _ = std::fs::remove_file(&tmp_path);
            return Err(err).with_context(|| format!("rename into {}", path.display()));
        }
        Ok(())
    }

    #[derive(Debug, Clone, PartialEq, Eq)]
    pub(crate) struct ShellCommand {
        pub program: String,
        pub args: Vec<String>,
    }

    impl ShellCommand {
        pub(crate) fn new(
            program: impl AsRef<std::ffi::OsStr>,
            args: impl IntoIterator<Item = impl Into<String>>,
        ) -> Self {
            Self {
                program: program.as_ref().to_string_lossy().into_owned(),
                args: args.into_iter().map(Into::into).collect(),
            }
        }
    }

    #[derive(Debug, Clone, PartialEq, Eq)]
    pub(crate) struct CommandOutput {
        pub ok: bool,
        pub stdout: String,
        pub stderr: String,
    }

    pub(crate) async fn run_command(
        command: &ShellCommand,
        cancel: &CancellationToken,
    ) -> anyhow::Result<CommandOutput> {
        if cancel.is_cancelled() {
            anyhow::bail!("cancelled");
        }
        let mut process = tokio::process::Command::new(&command.program);
        process
            .args(&command.args)
            .kill_on_drop(true)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped());
        let child = process
            .spawn()
            .with_context(|| format!("failed to run {}", command.program))?;
        let wait = child.wait_with_output();
        tokio::pin!(wait);
        let timeout = tokio::time::sleep(Duration::from_secs(15));
        tokio::pin!(timeout);
        tokio::select! {
            biased;
            _ = cancel.cancelled() => {
                anyhow::bail!("cancelled");
            }
            () = &mut timeout => {
                anyhow::bail!("{} timed out", command.program);
            }
            result = &mut wait => {
                let output = result.with_context(|| format!("{} failed", command.program))?;
                Ok(CommandOutput {
                    ok: output.status.success(),
                    stdout: String::from_utf8_lossy(&output.stdout).to_string(),
                    stderr: String::from_utf8_lossy(&output.stderr).to_string(),
                })
            }
        }
    }

    pub(crate) fn command_error(program: &str, output: &CommandOutput) -> anyhow::Error {
        let detail = output.stderr.trim();
        if detail.is_empty() {
            anyhow::anyhow!("{program} exited with an error")
        } else {
            anyhow::anyhow!(
                "{program} exited with an error: {}",
                truncate_chars(detail, 180)
            )
        }
    }

    pub(crate) fn is_executable(path: &Path) -> bool {
        let Ok(meta) = std::fs::metadata(path) else {
            return false;
        };
        if !meta.is_file() {
            return false;
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            meta.permissions().mode() & 0o111 != 0
        }
        #[cfg(not(unix))]
        {
            true
        }
    }

    pub(crate) fn find_executable(
        names: &[&str],
        extra_dirs: &[PathBuf],
        absolute: &[PathBuf],
    ) -> Option<PathBuf> {
        for path in absolute {
            if is_executable(path) {
                return Some(path.clone());
            }
        }
        let mut dirs = Vec::new();
        if let Some(path_var) = std::env::var_os("PATH") {
            dirs.extend(std::env::split_paths(&path_var));
        }
        dirs.extend(extra_dirs.iter().cloned());
        for directory in dirs {
            for name in names {
                for candidate in executable_names(name) {
                    let path = directory.join(&candidate);
                    if is_executable(&path) {
                        return Some(path);
                    }
                }
            }
        }
        None
    }

    fn executable_names(name: &str) -> Vec<String> {
        #[cfg(windows)]
        {
            let mut names = vec![name.to_owned()];
            if !name.to_ascii_lowercase().ends_with(".exe") {
                names.push(format!("{name}.exe"));
            }
            names
        }
        #[cfg(not(windows))]
        {
            vec![name.to_owned()]
        }
    }

    pub(crate) async fn spawn_detached(
        command: &ShellCommand,
        cancel: &CancellationToken,
    ) -> anyhow::Result<()> {
        if cancel.is_cancelled() {
            anyhow::bail!("cancelled");
        }
        let mut process = tokio::process::Command::new(&command.program);
        process
            .args(&command.args)
            .kill_on_drop(false)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        #[cfg(unix)]
        {
            process.process_group(0);
        }
        process
            .spawn()
            .with_context(|| format!("failed to launch {}", command.program))?;
        Ok(())
    }

    pub(crate) async fn blocking<T, F>(cancel: &CancellationToken, work: F) -> Option<T>
    where
        T: Send + 'static,
        F: FnOnce() -> T + Send + 'static,
    {
        if cancel.is_cancelled() {
            return None;
        }
        let task = tokio::task::spawn_blocking(work);
        tokio::select! {
            biased;
            _ = cancel.cancelled() => None,
            joined = task => joined.ok(),
        }
    }

    pub(crate) fn shorten_path(path: &Path) -> String {
        if let Some(home) = dirs::home_dir()
            && let Ok(stripped) = path.strip_prefix(&home)
        {
            if stripped.as_os_str().is_empty() {
                return "~".to_owned();
            }
            return format!("~/{}", stripped.display());
        }
        path.display().to_string()
    }

    pub(crate) fn outcome(toast: impl Into<String>, close: bool) -> PluginActionOutcome {
        PluginActionOutcome {
            close_launcher: close,
            toast: Some(toast.into()),
            ..PluginActionOutcome::default()
        }
    }
}
