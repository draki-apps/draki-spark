//! Pluggable frontmost-app file and directory context.
//!
//! Finder, terminals, editors, and third-party file managers all expose the same
//! [`ActiveContext`] so launcher navigation, search, hashing, archives, and plugins
//! do not each grow their own front-app probe. Platform calls are bounded and never
//! raise an Accessibility prompt; parsers stay pure so they run in unit tests.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};

const FINDER_ID: &str = "finder";
const TERMINAL_ID: &str = "terminal";
const EDITOR_ID: &str = "editor";
const FILE_MANAGER_ID: &str = "file-manager";

const APPLESCRIPT_TIMEOUT: Duration = Duration::from_millis(300);
const AUX_COMMAND_TIMEOUT: Duration = Duration::from_millis(200);
const MAX_PROCESS_DEPTH: u8 = 3;
const MAX_DESCENDANTS: usize = 48;
const MAX_WORKSPACE_WALK: usize = 6;
const WORKSPACE_MARKERS: [&str; 3] = [".git", "Cargo.toml", "package.json"];

const SELECTION_MARK: &str = "---selection---";
const WINDOW_MARK: &str = "---window---";
const DESKTOP_MARK: &str = "---desktop---";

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
        self.primary_selected().and_then(parent_directory)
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
        self.best_match(app).map(|provider| provider.id())
    }

    /// Probes the highest-priority matching provider. A match that returns `None`
    /// does not fall through, so a more specific provider can intentionally abstain.
    pub fn probe(&self, app: &FrontmostAppRef) -> Option<ActiveContext> {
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
        app_matches(app, FINDER_RULE)
    }

    fn probe(&self, app: &FrontmostAppRef) -> Option<ActiveContext> {
        if !self.matches(app) {
            return None;
        }
        let output = run_osascript(FINDER_SCRIPT, APPLESCRIPT_TIMEOUT)?;
        finder_context_from_output(&output, app, Path::exists, Path::is_dir)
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
        app_matches(app, TERMINAL_RULE)
    }

    fn probe(&self, app: &FrontmostAppRef) -> Option<ActiveContext> {
        if !self.matches(app) {
            return None;
        }
        let cwd = if let Some(script) = front_tab_script(app) {
            cwd_from_tty_script(script).or_else(|| app.pid.and_then(cwd_from_process_tree))
        } else {
            app.pid.and_then(cwd_from_process_tree)
        }?;
        Some(make_context(self.id(), app, Some(cwd), Vec::new()))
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
        app_matches(app, EDITOR_RULE)
    }

    fn probe(&self, app: &FrontmostAppRef) -> Option<ActiveContext> {
        probe_ax_document(self, app)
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
        app_matches(app, FILE_MANAGER_RULE)
    }

    fn probe(&self, app: &FrontmostAppRef) -> Option<ActiveContext> {
        probe_ax_document(self, app)
    }
}

struct AppRule {
    bundles: &'static [&'static str],
    prefixes: &'static [&'static str],
    names: &'static [&'static str],
}

const FINDER_RULE: AppRule = AppRule {
    bundles: &["com.apple.finder"],
    prefixes: &[],
    names: &["Finder"],
};

const TERMINAL_RULE: AppRule = AppRule {
    bundles: &[
        "com.mitchellh.ghostty",
        "com.googlecode.iterm2",
        "com.apple.Terminal",
        "dev.warp.Warp-Stable",
        "dev.warp.Warp",
        "com.github.wez.wezterm",
        "org.alacritty",
        "io.alacritty.Alacritty",
        "net.kovidgoyal.kitty",
        "org.tabby",
        "co.zeit.hyper",
        "org.gnome.Terminal",
        "org.kde.konsole",
        "org.wezfurlong.wezterm",
    ],
    prefixes: &[],
    names: &[
        "Ghostty",
        "iTerm2",
        "iTerm",
        "Terminal",
        "Warp",
        "WezTerm",
        "Alacritty",
        "alacritty",
        "kitty",
        "Tabby",
        "Hyper",
        "GNOME Terminal",
        "gnome-terminal",
        "Konsole",
        "konsole",
        "wezterm",
        "ghostty",
    ],
};

const EDITOR_RULE: AppRule = AppRule {
    bundles: &[
        "com.microsoft.VSCode",
        "com.microsoft.VSCodeInsiders",
        "com.todesktop.230313mzl4w4u92",
        "com.exafunction.windsurf",
        "dev.zed.Zed",
        "com.sublimetext.4",
        "com.apple.dt.Xcode",
    ],
    prefixes: &["com.jetbrains."],
    names: &[
        "Code",
        "Visual Studio Code",
        "Code - Insiders",
        "Visual Studio Code - Insiders",
        "Cursor",
        "Windsurf",
        "Zed",
        "Sublime Text",
        "Xcode",
        "IntelliJ IDEA",
        "RustRover",
        "WebStorm",
        "PyCharm",
        "GoLand",
        "CLion",
        "DataGrip",
        "Rider",
        "RubyMine",
        "PhpStorm",
    ],
};

const FILE_MANAGER_RULE: AppRule = AppRule {
    bundles: &[
        "com.cocoatech.PathFinder",
        "com.binarynights.ForkLift-3",
        "com.binarynights.ForkLift",
        "com.aone.qspace",
        "com.aone.qspacepro",
        "com.eltima.cmd1",
    ],
    prefixes: &[],
    names: &[
        "Path Finder",
        "ForkLift",
        "QSpace",
        "QSpace Pro",
        "Commander One",
    ],
};

fn app_matches(app: &FrontmostAppRef, rule: AppRule) -> bool {
    if !bundle_missing(app) {
        return rule.bundles.iter().any(|bundle| has_bundle(app, bundle))
            || rule
                .prefixes
                .iter()
                .any(|prefix| bundle_starts_with(app, prefix));
    }
    rule.names.iter().any(|name| name_eq(app, name))
}

fn bundle_missing(app: &FrontmostAppRef) -> bool {
    app.bundle_id.as_deref().map(str::is_empty).unwrap_or(true)
}

fn has_bundle(app: &FrontmostAppRef, expected: &str) -> bool {
    app.bundle_id.as_deref() == Some(expected)
}

fn bundle_starts_with(app: &FrontmostAppRef, prefix: &str) -> bool {
    app.bundle_id
        .as_deref()
        .is_some_and(|bundle| bundle.starts_with(prefix))
}

fn name_eq(app: &FrontmostAppRef, expected: &str) -> bool {
    app.name
        .as_deref()
        .is_some_and(|name| name.eq_ignore_ascii_case(expected))
}

fn make_context(
    provider_id: &str,
    app: &FrontmostAppRef,
    active_dir: Option<PathBuf>,
    selected_files: Vec<PathBuf>,
) -> ActiveContext {
    ActiveContext {
        provider_id: provider_id.to_string(),
        source_app: app.name.clone().unwrap_or_default(),
        source_bundle_id: app.bundle_id.clone().unwrap_or_default(),
        source_pid: app.pid,
        active_dir,
        selected_files,
    }
}

fn probe_ax_document(
    provider: &dyn ContextProvider,
    app: &FrontmostAppRef,
) -> Option<ActiveContext> {
    if !provider.matches(app) {
        return None;
    }
    let pid = app.pid.filter(|pid| *pid > 0)?;
    let raw = read_focused_ax_document(pid)?;
    context_from_document_url(provider.id(), app, &raw)
}

fn context_from_document_url(
    provider_id: &str,
    app: &FrontmostAppRef,
    raw: &str,
) -> Option<ActiveContext> {
    let path = parse_file_url(raw)?;
    context_from_document(provider_id, app, &path)
}

fn context_from_document(
    provider_id: &str,
    app: &FrontmostAppRef,
    document: &Path,
) -> Option<ActiveContext> {
    if document.is_dir() {
        return Some(make_context(
            provider_id,
            app,
            Some(document.to_path_buf()),
            Vec::new(),
        ));
    }
    if !document.is_file() {
        return None;
    }
    Some(make_context(
        provider_id,
        app,
        nearest_workspace_root(document),
        vec![document.to_path_buf()],
    ))
}

/// Percent-decodes a `file://` URL. Absolute POSIX paths are accepted too, because
/// a few AppKit hosts put a raw path in `AXDocument`.
fn parse_file_url(raw: &str) -> Option<PathBuf> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Ok(url) = url::Url::parse(trimmed) {
        if url.scheme() != "file" {
            return None;
        }
        return url.to_file_path().ok().map(normalize_path);
    }
    if trimmed.starts_with('/') {
        return Some(normalize_path(PathBuf::from(trimmed)));
    }
    None
}

fn normalize_path(path: PathBuf) -> PathBuf {
    let Some(text) = path.to_str() else {
        return path;
    };
    if text.len() > 1 && text.ends_with('/') {
        return PathBuf::from(text.trim_end_matches('/'));
    }
    path
}

/// Walks at most six ancestors looking for `.git`, `Cargo.toml`, or `package.json`.
/// Falls back to the file's parent (or the directory itself when `path` is a directory).
fn nearest_workspace_root(path: &Path) -> Option<PathBuf> {
    let start = if path.is_dir() {
        path.to_path_buf()
    } else {
        path.parent()?.to_path_buf()
    };
    let mut current = start.clone();
    for _ in 0..MAX_WORKSPACE_WALK {
        if has_workspace_marker(&current) {
            return Some(current);
        }
        if !current.pop() {
            break;
        }
    }
    Some(start)
}

fn has_workspace_marker(dir: &Path) -> bool {
    WORKSPACE_MARKERS
        .iter()
        .any(|marker| dir.join(marker).exists())
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct FinderPaths {
    selection: Vec<PathBuf>,
    window: Option<PathBuf>,
    desktop: Option<PathBuf>,
}

const FINDER_SCRIPT: &str = r#"set selectedPaths to ""
set windowPath to ""
set desktopPath to ""
try
  tell application id "com.apple.finder"
    try
      set theSelection to selection
      repeat with itemIndex from 1 to (count of theSelection)
        try
          set selectedPaths to selectedPaths & POSIX path of ((item itemIndex of theSelection) as alias) & linefeed
        end try
      end repeat
    end try
    try
      set windowPath to POSIX path of (target of front Finder window as alias)
    end try
  end tell
end try
try
  set desktopPath to POSIX path of (path to desktop folder)
end try
return "---selection---" & linefeed & selectedPaths & "---window---" & linefeed & windowPath & linefeed & "---desktop---" & linefeed & desktopPath"#;

fn finder_context_from_output(
    stdout: &str,
    app: &FrontmostAppRef,
    exists: impl Fn(&Path) -> bool,
    is_dir: impl Fn(&Path) -> bool,
) -> Option<ActiveContext> {
    let parsed = parse_finder_output(stdout);
    let selected = dedup_paths(parsed.selection.into_iter().filter(|path| exists(path)));
    if let Some(first) = selected.first()
        && let Some(directory) = parent_directory(first)
        && is_dir(&directory)
    {
        return Some(make_context(FINDER_ID, app, Some(directory), selected));
    }
    if let Some(directory) = parsed.window.filter(|path| is_dir(path)) {
        return Some(make_context(FINDER_ID, app, Some(directory), Vec::new()));
    }
    if let Some(directory) = parsed.desktop.filter(|path| is_dir(path)) {
        return Some(make_context(FINDER_ID, app, Some(directory), Vec::new()));
    }
    None
}

fn parse_finder_output(stdout: &str) -> FinderPaths {
    let normalized = stdout.replace("\r\n", "\n").replace('\r', "\n");
    let mut section = FinderSection::None;
    let mut selection = Vec::new();
    let mut window = None;
    let mut desktop = None;
    for line in normalized.lines() {
        let trimmed = line.trim();
        match trimmed {
            SELECTION_MARK => {
                section = FinderSection::Selection;
                continue;
            }
            WINDOW_MARK => {
                section = FinderSection::Window;
                continue;
            }
            DESKTOP_MARK => {
                section = FinderSection::Desktop;
                continue;
            }
            _ => {}
        }
        let Some(path) = absolute_path(trimmed) else {
            continue;
        };
        match section {
            FinderSection::Selection => selection.push(path),
            FinderSection::Window if window.is_none() => window = Some(path),
            FinderSection::Desktop if desktop.is_none() => desktop = Some(path),
            _ => {}
        }
    }
    FinderPaths {
        selection,
        window,
        desktop,
    }
}

#[derive(Clone, Copy)]
enum FinderSection {
    None,
    Selection,
    Window,
    Desktop,
}

fn absolute_path(line: &str) -> Option<PathBuf> {
    let trimmed = line.trim();
    if !trimmed.starts_with('/') {
        return None;
    }
    Some(normalize_path(PathBuf::from(trimmed)))
}

fn parent_directory(path: &Path) -> Option<PathBuf> {
    let parent = path.parent()?;
    if parent.as_os_str().is_empty() {
        return Some(PathBuf::from("/"));
    }
    Some(parent.to_path_buf())
}

fn dedup_paths(paths: impl IntoIterator<Item = PathBuf>) -> Vec<PathBuf> {
    let mut seen = HashSet::new();
    let mut unique = Vec::new();
    for path in paths {
        if seen.insert(path.clone()) {
            unique.push(path);
        }
    }
    unique
}

const TERMINAL_TTY_SCRIPT: &str = r#"try
  tell application id "com.apple.Terminal"
    if (count of windows) is 0 then
      return ""
    end if
    return tty of selected tab of front window
  end tell
on error
  return ""
end try"#;

const ITERM_TTY_SCRIPT: &str = r#"try
  tell application id "com.googlecode.iterm2"
    if (count of windows) is 0 then
      return ""
    end if
    return tty of current session of current window
  end tell
on error
  return ""
end try"#;

fn front_tab_script(app: &FrontmostAppRef) -> Option<&'static str> {
    if has_bundle(app, "com.apple.Terminal") || (bundle_missing(app) && name_eq(app, "Terminal")) {
        return Some(TERMINAL_TTY_SCRIPT);
    }
    if has_bundle(app, "com.googlecode.iterm2")
        || (bundle_missing(app) && (name_eq(app, "iTerm2") || name_eq(app, "iTerm")))
    {
        return Some(ITERM_TTY_SCRIPT);
    }
    None
}

fn cwd_from_tty_script(script: &str) -> Option<PathBuf> {
    let output = run_osascript(script, APPLESCRIPT_TIMEOUT)?;
    let tty = first_tty(&output)?;
    let (pid, name) = foreground_on_tty(tty)?;
    let cwd = read_process_cwd(pid)?;
    accept_directory(cwd, is_interactive_shell(&name))
}

fn first_tty(output: &str) -> Option<&str> {
    let line = output.lines().next()?.trim();
    if line.is_empty() || !line.contains("tty") {
        return None;
    }
    Some(line)
}

fn tty_arg(tty: &str) -> &str {
    tty.trim().strip_prefix("/dev/").unwrap_or(tty.trim())
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Descendant {
    pid: i32,
    depth: u8,
    name: String,
}

fn cwd_from_process_tree(root_pid: i32) -> Option<PathBuf> {
    if root_pid <= 0 {
        return None;
    }
    let descendants = collect_descendants(root_pid);
    let chosen = choose_descendant(&descendants)?;
    let cwd = read_process_cwd(chosen.pid)?;
    accept_directory(cwd, is_interactive_shell(&chosen.name))
}

fn collect_descendants(root_pid: i32) -> Vec<Descendant> {
    let mut descendants = Vec::new();
    let mut frontier = vec![root_pid];
    for depth in 1..=MAX_PROCESS_DEPTH {
        let mut next = Vec::new();
        for parent in frontier {
            if descendants.len() >= MAX_DESCENDANTS {
                return descendants;
            }
            for (pid, name) in children_of(parent) {
                if descendants.len() >= MAX_DESCENDANTS {
                    break;
                }
                descendants.push(Descendant { pid, depth, name });
                next.push(pid);
            }
        }
        if next.is_empty() {
            break;
        }
        frontier = next;
    }
    descendants
}

fn choose_descendant(descendants: &[Descendant]) -> Option<&Descendant> {
    let shells_exist = descendants
        .iter()
        .any(|item| is_interactive_shell(&item.name));
    descendants
        .iter()
        .filter(|item| !shells_exist || is_interactive_shell(&item.name))
        .max_by_key(|item| (item.depth, item.pid))
}

fn is_interactive_shell(name: &str) -> bool {
    let base = name.rsplit(['/', '\\']).next().unwrap_or(name);
    let base = base.strip_prefix('-').unwrap_or(base);
    matches!(base, "zsh" | "bash" | "fish" | "nu" | "sh" | "tmux")
}

/// Parses `lsof -Fn` cwd output (`p<pid>`, `fcwd`, `n<path>`).
#[cfg(any(target_os = "macos", test))]
fn parse_lsof_cwd(output: &str) -> Option<PathBuf> {
    let mut fd_is_cwd = false;
    let mut cwd = None;
    for raw_line in output.split(['\n', '\r']) {
        let Some(kind) = raw_line.chars().next() else {
            continue;
        };
        let rest = &raw_line[kind.len_utf8()..];
        match kind {
            'p' => fd_is_cwd = false,
            'f' => fd_is_cwd = rest == "cwd",
            'n' if fd_is_cwd && rest.starts_with('/') => cwd = Some(PathBuf::from(rest)),
            _ => {}
        }
    }
    cwd
}

fn parse_pgrep_children(output: &str) -> Vec<(i32, String)> {
    let mut children = Vec::new();
    for line in output.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let Some((pid_text, name)) = line.split_once(char::is_whitespace) else {
            continue;
        };
        let Ok(pid) = pid_text.parse::<i32>() else {
            continue;
        };
        let name = name.trim();
        if pid > 0 && !name.is_empty() {
            children.push((pid, name.to_string()));
        }
    }
    children
}

fn parse_ps_tty(output: &str) -> Option<(i32, String)> {
    let mut rows = Vec::new();
    for line in output.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let mut parts = line.split_whitespace();
        let Some(pid_text) = parts.next() else {
            continue;
        };
        let Ok(pid) = pid_text.parse::<i32>() else {
            continue;
        };
        let Some(stat) = parts.next() else {
            continue;
        };
        let Some(name) = parts.next() else {
            continue;
        };
        rows.push((pid, name.to_string(), stat.contains('+')));
    }
    if let Some((pid, name, _)) = rows
        .iter()
        .filter(|row| row.2 && is_interactive_shell(&row.1))
        .max_by_key(|row| row.0)
    {
        return Some((*pid, name.clone()));
    }
    if let Some((pid, name, _)) = rows.iter().filter(|row| row.2).max_by_key(|row| row.0) {
        return Some((*pid, name.clone()));
    }
    if let Some((pid, name, _)) = rows
        .iter()
        .filter(|row| is_interactive_shell(&row.1))
        .max_by_key(|row| row.0)
    {
        return Some((*pid, name.clone()));
    }
    let (pid, name, _) = rows.last()?;
    Some((*pid, name.clone()))
}

fn accept_directory(path: PathBuf, allow_root: bool) -> Option<PathBuf> {
    if path.as_os_str().is_empty() || !path.is_dir() {
        return None;
    }
    if path == Path::new("/") && !allow_root {
        return None;
    }
    Some(path)
}

fn read_process_cwd(pid: i32) -> Option<PathBuf> {
    if pid <= 0 {
        return None;
    }
    #[cfg(target_os = "macos")]
    {
        if let Some(path) = cwd_from_proc_pidinfo(pid)
            && !path.as_os_str().is_empty()
        {
            return Some(path);
        }
        cwd_from_lsof(pid)
    }
    #[cfg(target_os = "linux")]
    {
        cwd_from_procfs(pid)
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    {
        None
    }
}

#[cfg(target_os = "linux")]
fn cwd_from_procfs(pid: i32) -> Option<PathBuf> {
    let path = std::fs::read_link(format!("/proc/{pid}/cwd")).ok()?;
    if path.as_os_str().is_empty() {
        None
    } else {
        Some(path)
    }
}

fn children_of(parent: i32) -> Vec<(i32, String)> {
    #[cfg(target_os = "linux")]
    if let Some(children) = linux_proc_children(parent) {
        return children;
    }
    let Some(bytes) = run_command(
        pgrep_program(),
        &["-l", "-P", &parent.to_string()],
        AUX_COMMAND_TIMEOUT,
    ) else {
        return Vec::new();
    };
    parse_pgrep_children(&String::from_utf8_lossy(&bytes))
}

fn pgrep_program() -> &'static str {
    if Path::new("/usr/bin/pgrep").is_file() {
        "/usr/bin/pgrep"
    } else {
        "pgrep"
    }
}

#[cfg(any(test, target_os = "linux"))]
fn parse_proc_children_file(text: &str) -> Vec<i32> {
    text.split_whitespace()
        .filter_map(|token| token.parse::<i32>().ok())
        .filter(|pid| *pid > 0)
        .collect()
}

#[cfg(any(test, target_os = "linux"))]
fn proc_comm_name(text: &str) -> Option<String> {
    let name = text.trim();
    if name.is_empty() {
        None
    } else {
        Some(name.to_owned())
    }
}

#[cfg(target_os = "linux")]
fn linux_proc_children(parent: i32) -> Option<Vec<(i32, String)>> {
    if parent <= 0 {
        return None;
    }
    let tasks = std::fs::read_dir(format!("/proc/{parent}/task")).ok()?;
    let mut pids = std::collections::BTreeSet::new();
    let mut saw_children_file = false;
    for task in tasks.flatten() {
        let path = task.path().join("children");
        if let Ok(text) = std::fs::read_to_string(path) {
            saw_children_file = true;
            pids.extend(parse_proc_children_file(&text));
        }
    }
    if !saw_children_file {
        return None;
    }
    let mut children = Vec::new();
    for pid in pids {
        let name = std::fs::read_to_string(format!("/proc/{pid}/comm"))
            .ok()
            .and_then(|text| proc_comm_name(&text))
            .unwrap_or_else(|| format!("pid-{pid}"));
        children.push((pid, name));
    }
    Some(children)
}

fn foreground_on_tty(tty: &str) -> Option<(i32, String)> {
    let spec = tty_arg(tty).to_string();
    let bytes = run_command(
        "/bin/ps",
        &["-t", &spec, "-o", "pid=,stat=,comm="],
        AUX_COMMAND_TIMEOUT,
    )?;
    parse_ps_tty(&String::from_utf8_lossy(&bytes))
}

#[cfg(any(target_os = "macos", test))]
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn cwd_from_lsof(pid: i32) -> Option<PathBuf> {
    let bytes = run_command(
        "/usr/sbin/lsof",
        &["-a", "-p", &pid.to_string(), "-d", "cwd", "-Fn"],
        AUX_COMMAND_TIMEOUT,
    )?;
    parse_lsof_cwd(&String::from_utf8_lossy(&bytes))
}

fn run_osascript(script: &str, timeout: Duration) -> Option<String> {
    let bytes = run_command("/usr/bin/osascript", &["-e", script], timeout)?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

fn run_command(program: &str, args: &[&str], timeout: Duration) -> Option<Vec<u8>> {
    #[cfg(unix)]
    {
        run_command_timed(program, args, timeout)
    }
    #[cfg(not(unix))]
    {
        let _ = (program, args, timeout);
        None
    }
}

#[cfg(unix)]
struct KillOnDrop(Option<std::process::Child>);

#[cfg(unix)]
impl Drop for KillOnDrop {
    fn drop(&mut self) {
        if let Some(mut child) = self.0.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

#[cfg(unix)]
fn run_command_timed(program: &str, args: &[&str], timeout: Duration) -> Option<Vec<u8>> {
    use std::io::Read;
    use std::process::{Command, Stdio};
    use std::thread;
    use std::time::Instant;

    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut stdout = child.stdout.take()?;
    let reader = thread::spawn(move || {
        let mut output = Vec::new();
        let _ = stdout.read_to_end(&mut output);
        output
    });
    let mut guard = KillOnDrop(Some(child));
    let started = Instant::now();
    let status = loop {
        let Some(child) = guard.0.as_mut() else {
            break None;
        };
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) if started.elapsed() >= timeout => break None,
            Ok(None) => thread::sleep(Duration::from_millis(10)),
            Err(_) => break None,
        }
    };
    let succeeded = status.is_some_and(|status| status.success());
    if succeeded {
        drop(guard.0.take());
    }
    drop(guard);
    let output = reader.join().ok()?;
    succeeded.then_some(output)
}

#[cfg(target_os = "macos")]
const PROC_PIDVNODEPATHINFO: i32 = 9;
#[cfg(target_os = "macos")]
const MAXPATHLEN: usize = 1024;

#[cfg(target_os = "macos")]
#[repr(C)]
#[allow(dead_code)]
struct VinfoStat {
    vst_dev: u32,
    vst_mode: u16,
    vst_nlink: u16,
    vst_ino: u64,
    vst_uid: u32,
    vst_gid: u32,
    vst_atime: i64,
    vst_atimensec: i64,
    vst_mtime: i64,
    vst_mtimensec: i64,
    vst_ctime: i64,
    vst_ctimensec: i64,
    vst_birthtime: i64,
    vst_birthtimensec: i64,
    vst_size: i64,
    vst_blocks: i64,
    vst_blksize: i32,
    vst_flags: u32,
    vst_gen: u32,
    vst_rdev: u32,
    vst_qspare: [i64; 2],
}

#[cfg(target_os = "macos")]
#[repr(C)]
#[allow(dead_code)]
struct Fsid {
    val: [i32; 2],
}

#[cfg(target_os = "macos")]
#[repr(C)]
#[allow(dead_code)]
struct VnodeInfo {
    vi_stat: VinfoStat,
    vi_type: i32,
    vi_pad: i32,
    vi_fsid: Fsid,
}

#[cfg(target_os = "macos")]
#[repr(C)]
#[allow(dead_code)]
struct VnodeInfoPath {
    vip_vi: VnodeInfo,
    vip_path: [u8; MAXPATHLEN],
}

#[cfg(target_os = "macos")]
#[repr(C)]
#[allow(dead_code)]
struct ProcVnodePathInfo {
    pvi_cdir: VnodeInfoPath,
    pvi_rdir: VnodeInfoPath,
}

#[cfg(target_os = "macos")]
const _: () = assert!(std::mem::size_of::<ProcVnodePathInfo>() == 2352);
#[cfg(target_os = "macos")]
const _: () = assert!(std::mem::offset_of!(ProcVnodePathInfo, pvi_rdir) == 1176);
#[cfg(target_os = "macos")]
const _: () = assert!(std::mem::offset_of!(VnodeInfoPath, vip_path) == 152);

#[cfg(target_os = "macos")]
#[link(name = "proc")]
unsafe extern "C" {
    fn proc_pidinfo(
        pid: i32,
        flavor: i32,
        arg: u64,
        buffer: *mut std::ffi::c_void,
        buffersize: i32,
    ) -> i32;
}

#[cfg(target_os = "macos")]
fn cwd_from_proc_pidinfo(pid: i32) -> Option<PathBuf> {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;

    if pid <= 0 {
        return None;
    }
    let mut info = std::mem::MaybeUninit::<ProcVnodePathInfo>::zeroed();
    let written = unsafe {
        proc_pidinfo(
            pid,
            PROC_PIDVNODEPATHINFO,
            0,
            info.as_mut_ptr().cast(),
            std::mem::size_of::<ProcVnodePathInfo>() as i32,
        )
    };
    if written <= 0 {
        return None;
    }
    let info = unsafe { info.assume_init() };
    let bytes = &info.pvi_cdir.vip_path;
    let end = bytes
        .iter()
        .position(|byte| *byte == 0)
        .unwrap_or(bytes.len());
    if end == 0 {
        return None;
    }
    let path = PathBuf::from(OsStr::from_bytes(&bytes[..end]));
    if path.as_os_str().is_empty() {
        None
    } else {
        Some(path)
    }
}

fn read_focused_ax_document(pid: i32) -> Option<String> {
    #[cfg(target_os = "macos")]
    {
        ax::focused_document(pid)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = pid;
        None
    }
}

#[cfg(target_os = "macos")]
mod ax {
    use std::ffi::{CStr, CString, c_char, c_void};

    const CF_STRING_UTF8: u32 = 0x0800_0100;

    struct CfRef(*mut c_void);

    impl CfRef {
        fn from_owned(ptr: *mut c_void) -> Option<Self> {
            if ptr.is_null() { None } else { Some(Self(ptr)) }
        }

        fn as_ptr(&self) -> *mut c_void {
            self.0
        }
    }

    impl Drop for CfRef {
        fn drop(&mut self) {
            unsafe { CFRelease(self.0.cast()) }
        }
    }

    pub(super) fn focused_document(pid: i32) -> Option<String> {
        if pid <= 0 || unsafe { AXIsProcessTrusted() } == 0 {
            return None;
        }
        let app = CfRef::from_owned(unsafe { AXUIElementCreateApplication(pid) })?;
        unsafe { AXUIElementSetMessagingTimeout(app.as_ptr(), 0.3) };
        let window_attr = cf_string("AXFocusedWindow")?;
        let window = copy_value(app.as_ptr(), window_attr.as_ptr())?;
        unsafe { AXUIElementSetMessagingTimeout(window.as_ptr(), 0.3) };
        let document_attr = cf_string("AXDocument")?;
        let document = copy_value(window.as_ptr(), document_attr.as_ptr())?;
        cf_to_string(document.as_ptr())
    }

    fn copy_value(element: *mut c_void, attribute: *const c_void) -> Option<CfRef> {
        let mut value: *const c_void = std::ptr::null();
        let status = unsafe { AXUIElementCopyAttributeValue(element, attribute, &mut value) };
        if status != 0 {
            return None;
        }
        CfRef::from_owned(value.cast_mut())
    }

    fn cf_string(text: &str) -> Option<CfRef> {
        let c_text = CString::new(text).ok()?;
        let created =
            unsafe { CFStringCreateWithCString(std::ptr::null(), c_text.as_ptr(), CF_STRING_UTF8) };
        CfRef::from_owned(created.cast_mut())
    }

    fn cf_to_string(value: *const c_void) -> Option<String> {
        if value.is_null() || unsafe { CFGetTypeID(value) } != unsafe { CFStringGetTypeID() } {
            return None;
        }
        if let Some(text) = c_string_ptr(value) {
            return Some(text);
        }
        let length = unsafe { CFStringGetLength(value) };
        if length < 0 {
            return None;
        }
        let max = unsafe { CFStringGetMaximumSizeForEncoding(length, CF_STRING_UTF8) };
        if max < 0 {
            return None;
        }
        let mut buffer = vec![0u8; max as usize + 1];
        let ok = unsafe {
            CFStringGetCString(
                value,
                buffer.as_mut_ptr().cast(),
                buffer.len() as isize,
                CF_STRING_UTF8,
            )
        };
        if ok == 0 {
            return None;
        }
        c_string_from_buf(&buffer)
    }

    fn c_string_ptr(value: *const c_void) -> Option<String> {
        let ptr = unsafe { CFStringGetCStringPtr(value, CF_STRING_UTF8) };
        if ptr.is_null() {
            return None;
        }
        Some(
            unsafe { CStr::from_ptr(ptr) }
                .to_string_lossy()
                .into_owned(),
        )
    }

    fn c_string_from_buf(buffer: &[u8]) -> Option<String> {
        let end = buffer
            .iter()
            .position(|byte| *byte == 0)
            .unwrap_or(buffer.len());
        String::from_utf8(buffer[..end].to_vec()).ok()
    }

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFRelease(cf: *const c_void);
        fn CFGetTypeID(cf: *const c_void) -> usize;
        fn CFStringGetTypeID() -> usize;
        fn CFStringCreateWithCString(
            alloc: *const c_void,
            cstr: *const c_char,
            encoding: u32,
        ) -> *const c_void;
        fn CFStringGetLength(value: *const c_void) -> isize;
        fn CFStringGetMaximumSizeForEncoding(length: isize, encoding: u32) -> isize;
        fn CFStringGetCString(
            value: *const c_void,
            buffer: *mut c_char,
            buffer_size: isize,
            encoding: u32,
        ) -> u8;
        fn CFStringGetCStringPtr(value: *const c_void, encoding: u32) -> *const c_char;
    }

    #[link(name = "ApplicationServices", kind = "framework")]
    unsafe extern "C" {
        fn AXIsProcessTrusted() -> u8;
        fn AXUIElementCreateApplication(pid: i32) -> *mut c_void;
        fn AXUIElementCopyAttributeValue(
            element: *mut c_void,
            attribute: *const c_void,
            value: *mut *const c_void,
        ) -> i32;
        fn AXUIElementSetMessagingTimeout(element: *mut c_void, timeout_seconds: f32) -> i32;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicBool, Ordering};

    struct TempTree(PathBuf);

    impl TempTree {
        fn new(label: &str) -> Self {
            let path = std::env::temp_dir().join(format!(
                "spark-context-{label}-{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .expect("clock")
                    .as_nanos()
            ));
            fs::create_dir_all(&path).expect("temp dir");
            Self(path)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempTree {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn app_ref(bundle: Option<&str>, name: Option<&str>) -> FrontmostAppRef {
        FrontmostAppRef {
            pid: Some(42),
            bundle_id: bundle.map(str::to_string),
            name: name.map(str::to_string),
        }
    }

    fn finder_app() -> FrontmostAppRef {
        app_ref(Some("com.apple.finder"), Some("Finder"))
    }

    struct FixedProvider {
        ident: &'static str,
        bundle: &'static str,
        available: bool,
    }

    impl ContextProvider for FixedProvider {
        fn id(&self) -> &'static str {
            self.ident
        }

        fn matches(&self, app: &FrontmostAppRef) -> bool {
            app.bundle_id.as_deref() == Some(self.bundle)
        }

        fn probe(&self, app: &FrontmostAppRef) -> Option<ActiveContext> {
            self.available
                .then(|| make_context(self.ident, app, Some(PathBuf::from("/tmp")), Vec::new()))
        }
    }

    struct SlowProvider {
        entered: Arc<AtomicBool>,
        finished: Arc<AtomicBool>,
        release: Mutex<std::sync::mpsc::Receiver<()>>,
    }

    struct ReleaseOnDrop(Option<std::sync::mpsc::Sender<()>>);

    impl Drop for ReleaseOnDrop {
        fn drop(&mut self) {
            if let Some(sender) = self.0.take() {
                let _ = sender.send(());
            }
        }
    }

    impl ContextProvider for SlowProvider {
        fn id(&self) -> &'static str {
            "slow"
        }

        fn matches(&self, _app: &FrontmostAppRef) -> bool {
            true
        }

        fn probe(&self, app: &FrontmostAppRef) -> Option<ActiveContext> {
            self.entered.store(true, Ordering::SeqCst);
            let _ = self
                .release
                .lock()
                .unwrap_or_else(|err| err.into_inner())
                .recv();
            self.finished.store(true, Ordering::SeqCst);
            Some(make_context(
                self.id(),
                app,
                Some(PathBuf::from("/tmp")),
                Vec::new(),
            ))
        }
    }

    #[test]
    fn matches_bundle_ids_and_fallback_names() {
        let registry = ContextProviderRegistry::with_defaults();
        let cases = [
            (Some("com.apple.finder"), None, Some("finder")),
            (None, Some("Finder"), Some("finder")),
            (Some(""), Some("finder"), Some("finder")),
            (Some("com.mitchellh.ghostty"), None, Some("terminal")),
            (None, Some("Ghostty"), Some("terminal")),
            (
                Some("com.googlecode.iterm2"),
                Some("iTerm2"),
                Some("terminal"),
            ),
            (Some("com.apple.Terminal"), None, Some("terminal")),
            (None, Some("Terminal"), Some("terminal")),
            (Some("dev.warp.Warp-Stable"), None, Some("terminal")),
            (Some("dev.warp.Warp"), None, Some("terminal")),
            (Some("com.github.wez.wezterm"), None, Some("terminal")),
            (Some("org.alacritty"), None, Some("terminal")),
            (Some("net.kovidgoyal.kitty"), None, Some("terminal")),
            (None, Some("kitty"), Some("terminal")),
            (Some("org.tabby"), None, Some("terminal")),
            (Some("co.zeit.hyper"), None, Some("terminal")),
            (Some("com.microsoft.VSCode"), None, Some("editor")),
            (Some("com.microsoft.VSCodeInsiders"), None, Some("editor")),
            (None, Some("Code"), Some("editor")),
            (Some("com.todesktop.230313mzl4w4u92"), None, Some("editor")),
            (None, Some("Cursor"), Some("editor")),
            (Some("dev.zed.Zed"), None, Some("editor")),
            (None, Some("Zed"), Some("editor")),
            (Some("com.exafunction.windsurf"), None, Some("editor")),
            (Some("com.sublimetext.4"), None, Some("editor")),
            (Some("com.apple.dt.Xcode"), None, Some("editor")),
            (Some("com.jetbrains.intellij"), None, Some("editor")),
            (Some("com.cocoatech.PathFinder"), None, Some("file-manager")),
            (None, Some("Path Finder"), Some("file-manager")),
            (
                Some("com.binarynights.ForkLift-3"),
                None,
                Some("file-manager"),
            ),
            (
                Some("com.binarynights.ForkLift"),
                None,
                Some("file-manager"),
            ),
            (Some("com.aone.qspace"), None, Some("file-manager")),
            (Some("com.aone.qspacepro"), None, Some("file-manager")),
            (Some("com.eltima.cmd1"), None, Some("file-manager")),
            (Some("com.apple.Safari"), Some("Safari"), None),
            (Some("com.apple.Notes"), Some("Notes"), None),
            (None, Some("Safari"), None),
            (None, Some("Notes"), None),
            (Some("com.apple.Safari"), Some("Finder"), None),
            (Some("com.jetbrains"), None, None),
        ];
        for (bundle, name, expected) in cases {
            let app = app_ref(bundle, name);
            assert_eq!(
                registry.matching_provider_id(&app),
                expected,
                "bundle={bundle:?} name={name:?}"
            );
        }
    }

    fn finder_script(
        selection: &[PathBuf],
        window: Option<&Path>,
        desktop: Option<&Path>,
    ) -> String {
        let render = |path: &Path| path.to_string_lossy().replace('\\', "/");
        let mut output = String::from("---selection---\n");
        for path in selection {
            output.push_str(&render(path));
            output.push('\n');
        }
        output.push_str("---window---\n");
        if let Some(path) = window {
            output.push_str(&render(path));
            output.push('\n');
        }
        output.push_str("---desktop---\n");
        if let Some(path) = desktop {
            output.push_str(&render(path));
            output.push('\n');
        }
        output
    }

    #[test]
    fn finder_parser_covers_selection_window_and_desktop() {
        let docs = PathBuf::from("/Users/test/Docs");
        let projects = docs.join("Projects");
        let desktop = PathBuf::from("/Users/test/Desktop");
        let downloads = PathBuf::from("/Users/test/Downloads");
        let notes = docs.join("notes.txt");
        let first = docs.join("a.txt");
        let second = docs.join("b.txt");
        let broken = docs.join("broken-alias");
        let app = finder_app();
        let dirs = [
            docs.clone(),
            projects.clone(),
            desktop.clone(),
            downloads.clone(),
        ];
        let files = [notes.clone(), first.clone(), second.clone()];
        let exists = |path: &Path| {
            dirs.iter().any(|dir| dir == path) || files.iter().any(|file| file == path)
        };
        let is_dir = |path: &Path| dirs.iter().any(|dir| dir == path);

        let single = finder_context_from_output(
            &finder_script(std::slice::from_ref(&notes), Some(&docs), Some(&desktop)),
            &app,
            exists,
            is_dir,
        )
        .expect("single file");
        assert_eq!(single.active_dir.as_deref(), Some(docs.as_path()));
        assert_eq!(single.selected_files, vec![notes.clone()]);
        assert_eq!(single.primary_selected(), Some(notes.as_path()));
        assert_eq!(single.effective_dir().as_deref(), Some(docs.as_path()));
        assert!(!single.is_empty());
        assert_eq!(single.provider_id, "finder");
        assert_eq!(single.source_app, "Finder");
        assert_eq!(single.source_bundle_id, "com.apple.finder");

        let multiple = finder_context_from_output(
            &finder_script(
                &[first.clone(), second.clone(), first.clone()],
                Some(&docs),
                Some(&desktop),
            ),
            &app,
            exists,
            is_dir,
        )
        .expect("multiple files");
        assert_eq!(multiple.active_dir.as_deref(), Some(docs.as_path()));
        assert_eq!(multiple.selected_files, vec![first, second]);

        let folder = finder_context_from_output(
            &finder_script(
                std::slice::from_ref(&projects),
                Some(&projects),
                Some(&desktop),
            ),
            &app,
            exists,
            is_dir,
        )
        .expect("selected folder");
        assert_eq!(folder.active_dir.as_deref(), Some(docs.as_path()));
        assert_eq!(folder.selected_files, vec![projects]);
        assert_ne!(folder.active_dir.as_deref(), folder.primary_selected());

        let window = finder_context_from_output(
            &finder_script(&[], Some(&downloads), Some(&desktop)),
            &app,
            exists,
            is_dir,
        )
        .expect("window target");
        assert_eq!(window.active_dir.as_deref(), Some(downloads.as_path()));
        assert!(window.selected_files.is_empty());

        assert!(
            finder_context_from_output(
                "---selection---\nmissing value\n---window---\nmissing value\n---desktop---\n",
                &app,
                exists,
                is_dir,
            )
            .is_none()
        );
        let desktop_script = format!(
            "---selection---\n---window---\n---desktop---\n{}\n",
            desktop.to_string_lossy().replace('\\', "/")
        );
        let desktop_ctx = finder_context_from_output(&desktop_script, &app, exists, is_dir)
            .expect("desktop fallback");
        assert_eq!(desktop_ctx.active_dir.as_deref(), Some(desktop.as_path()));
        assert!(desktop_ctx.selected_files.is_empty());

        let broken_script = format!(
            "---selection---\nmissing value\n{broken}\n---window---\n{docs}\n---desktop---\n{desktop}\n",
            broken = broken.to_string_lossy().replace('\\', "/"),
            docs = docs.to_string_lossy().replace('\\', "/"),
            desktop = desktop.to_string_lossy().replace('\\', "/")
        );
        let recovered = finder_context_from_output(&broken_script, &app, exists, is_dir)
            .expect("broken alias falls back to the window");
        assert_eq!(recovered.active_dir.as_deref(), Some(docs.as_path()));
        assert!(recovered.selected_files.is_empty());

        let no_dir = ActiveContext {
            provider_id: "finder".to_string(),
            source_app: String::new(),
            source_bundle_id: String::new(),
            source_pid: None,
            active_dir: None,
            selected_files: vec![notes.clone()],
        };
        assert_eq!(no_dir.effective_dir().as_deref(), Some(docs.as_path()));
        assert!(!no_dir.is_empty());
        let empty = ActiveContext {
            selected_files: Vec::new(),
            active_dir: None,
            ..no_dir
        };
        assert!(empty.is_empty());
        assert_eq!(empty.effective_dir(), None);
    }

    #[test]
    fn parses_percent_encoded_file_urls() {
        #[cfg(unix)]
        {
            let spaced = PathBuf::from("/Users/foo/My Documents/notes.txt");
            assert_eq!(
                parse_file_url("file:///Users/foo/My%20Documents/notes.txt").expect("space"),
                spaced
            );
            let chinese = PathBuf::from("/Users/foo/文档/说明.txt");
            assert_eq!(
                parse_file_url("file:///Users/foo/%E6%96%87%E6%A1%A3/%E8%AF%B4%E6%98%8E.txt")
                    .expect("chinese"),
                chinese
            );
            let round_trip = url::Url::from_file_path(&chinese).expect("url");
            assert!(round_trip.as_str().contains('%'));
            assert_eq!(
                parse_file_url(round_trip.as_str()).expect("round trip"),
                chinese
            );
        }
        #[cfg(windows)]
        {
            let spaced = PathBuf::from(r"C:\Users\foo\My Documents\notes.txt");
            assert_eq!(
                parse_file_url("file:///C:/Users/foo/My%20Documents/notes.txt").expect("space"),
                spaced
            );
            let chinese = PathBuf::from(r"C:\Users\foo\文档\说明.txt");
            assert_eq!(
                parse_file_url("file:///C:/Users/foo/%E6%96%87%E6%A1%A3/%E8%AF%B4%E6%98%8E.txt")
                    .expect("chinese"),
                chinese
            );
            let round_trip = url::Url::from_file_path(&chinese).expect("url");
            assert!(round_trip.as_str().contains('%'));
            assert_eq!(
                parse_file_url(round_trip.as_str()).expect("round trip"),
                chinese
            );
        }
        assert!(parse_file_url("https://example.com/%E6%96%87%E6%A1%A3").is_none());
        assert!(parse_file_url("").is_none());
    }

    #[test]
    fn workspace_root_finds_git_ancestor_or_parent() {
        let root = TempTree::new("git");
        fs::create_dir_all(root.path().join("src")).unwrap();
        fs::write(root.path().join(".git"), b"gitdir: nested\n").unwrap();
        let file = root.path().join("src/main.rs");
        fs::write(&file, b"fn main() {}\n").unwrap();
        assert_eq!(nearest_workspace_root(&file).unwrap(), root.path());

        let cargo = TempTree::new("cargo");
        fs::create_dir_all(cargo.path().join("src")).unwrap();
        fs::write(cargo.path().join("Cargo.toml"), b"[package]\n").unwrap();
        let lib = cargo.path().join("src/lib.rs");
        fs::write(&lib, b"").unwrap();
        assert_eq!(nearest_workspace_root(&lib).unwrap(), cargo.path());

        let loose = TempTree::new("loose");
        let note = loose.path().join("note.txt");
        fs::write(&note, b"n").unwrap();
        assert_eq!(nearest_workspace_root(&note).unwrap(), loose.path());

        let deep = TempTree::new("deep");
        fs::write(deep.path().join(".git"), b"x").unwrap();
        let mut within = deep.path().to_path_buf();
        for name in ["l1", "l2", "l3", "l4", "l5"] {
            within.push(name);
        }
        fs::create_dir_all(&within).unwrap();
        let near = within.join("main.rs");
        fs::write(&near, b"x").unwrap();
        assert_eq!(nearest_workspace_root(&near).unwrap(), deep.path());

        let mut too_far = within.clone();
        too_far.push("l6");
        fs::create_dir_all(&too_far).unwrap();
        let far = too_far.join("main.rs");
        fs::write(&far, b"x").unwrap();
        assert_eq!(nearest_workspace_root(&far).unwrap(), too_far);
    }

    #[test]
    fn parses_lsof_fn_cwd_record() {
        let path = parse_lsof_cwd("p123\nfcwd\nn/Users/foo/bar\n").expect("cwd");
        assert_eq!(path, PathBuf::from("/Users/foo/bar"));
        assert!(parse_lsof_cwd("p123\nftxt\nn/usr/bin/zsh\n").is_none());
        assert!(parse_lsof_cwd("p9\nn/Users/foo/bar\nfcwd\n").is_none());
        assert!(parse_lsof_cwd("").is_none());
    }

    #[test]
    fn prefers_deep_shells_and_foreground_tty_processes() {
        let descendants = vec![
            Descendant {
                pid: 10,
                depth: 1,
                name: "zsh".to_string(),
            },
            Descendant {
                pid: 50,
                depth: 3,
                name: "node".to_string(),
            },
            Descendant {
                pid: 12,
                depth: 2,
                name: "-fish".to_string(),
            },
        ];
        let chosen = choose_descendant(&descendants).unwrap();
        assert_eq!(chosen.pid, 12);

        let plain = vec![
            Descendant {
                pid: 4,
                depth: 3,
                name: "ruby".to_string(),
            },
            Descendant {
                pid: 9,
                depth: 2,
                name: "node".to_string(),
            },
        ];
        assert_eq!(choose_descendant(&plain).unwrap().pid, 4);
        assert!(is_interactive_shell("/bin/bash"));
        assert!(is_interactive_shell("nu"));
        assert!(!is_interactive_shell("ssh"));

        let tty = parse_ps_tty("  10 S    node\n  22 S+   zsh\n  21 S+   less\n").unwrap();
        assert_eq!(tty, (22, "zsh".to_string()));
        assert_eq!(
            parse_pgrep_children("15 zsh\n16 /bin/bash\n"),
            vec![(15, "zsh".to_string()), (16, "/bin/bash".to_string())]
        );
    }

    #[test]
    fn registry_registration_priority_and_override() {
        let defaults = ContextProviderRegistry::with_defaults();
        let ids: Vec<_> = defaults
            .providers
            .iter()
            .map(|provider| provider.id())
            .collect();
        assert_eq!(ids, vec!["finder", "terminal", "editor", "file-manager"]);

        let mut registry = ContextProviderRegistry::default();
        registry.register(Arc::new(FixedProvider {
            ident: "low",
            bundle: "com.example.custom",
            available: true,
        }));
        registry.register(Arc::new(FixedProvider {
            ident: "high",
            bundle: "com.example.custom",
            available: true,
        }));
        let custom = app_ref(Some("com.example.custom"), Some("Custom"));
        assert_eq!(registry.matching_provider_id(&custom), Some("high"));
        assert_eq!(registry.probe(&custom).unwrap().provider_id, "high");

        registry.register(Arc::new(FixedProvider {
            ident: "blocker",
            bundle: "com.example.custom",
            available: false,
        }));
        assert_eq!(registry.matching_provider_id(&custom), Some("blocker"));
        assert!(registry.probe(&custom).is_none());

        let mut registry = ContextProviderRegistry::with_defaults();
        registry.register(Arc::new(FixedProvider {
            ident: "plugin-finder",
            bundle: "com.apple.finder",
            available: true,
        }));
        assert_eq!(
            registry.matching_provider_id(&finder_app()),
            Some("plugin-finder")
        );
        assert_eq!(
            registry.probe(&finder_app()).unwrap().provider_id,
            "plugin-finder"
        );
        assert_eq!(
            registry.matching_provider_id(&app_ref(Some("com.mitchellh.ghostty"), None)),
            Some("terminal")
        );
        assert!(
            registry
                .matching_provider_id(&app_ref(Some("com.apple.Safari"), None))
                .is_none()
        );
    }

    #[tokio::test]
    async fn probe_async_returns_before_a_slow_provider_finishes() {
        let entered = Arc::new(AtomicBool::new(false));
        let finished = Arc::new(AtomicBool::new(false));
        let (release_tx, release_rx) = std::sync::mpsc::channel();
        let _unblock = ReleaseOnDrop(Some(release_tx));
        let registry = Arc::new({
            let mut registry = ContextProviderRegistry::default();
            registry.register(Arc::new(SlowProvider {
                entered: Arc::clone(&entered),
                finished: Arc::clone(&finished),
                release: Mutex::new(release_rx),
            }));
            registry
        });
        let probe = tokio::spawn({
            let registry = Arc::clone(&registry);
            async move {
                registry
                    .probe_async(finder_app(), Duration::from_millis(200))
                    .await
            }
        });
        let started = tokio::time::timeout(Duration::from_secs(2), async {
            while !entered.load(Ordering::SeqCst) {
                tokio::task::yield_now().await;
            }
        })
        .await;
        assert!(started.is_ok(), "slow provider did not start");
        assert!(
            !finished.load(Ordering::SeqCst),
            "slow provider finished before it was released"
        );
        let result = tokio::time::timeout(Duration::from_secs(2), probe)
            .await
            .expect("probe_async hung past the slow provider")
            .expect("probe task panicked");
        assert!(result.is_none());
        assert!(!finished.load(Ordering::SeqCst));
        drop(_unblock);
        let released = tokio::time::timeout(Duration::from_secs(2), async {
            while !finished.load(Ordering::SeqCst) {
                tokio::task::yield_now().await;
            }
        })
        .await;
        assert!(released.is_ok(), "slow provider did not exit after release");

        let fast = Arc::new({
            let mut registry = ContextProviderRegistry::default();
            registry.register(Arc::new(FixedProvider {
                ident: "fast",
                bundle: "com.apple.finder",
                available: true,
            }));
            registry
        });
        let result = fast
            .probe_async(finder_app(), Duration::from_secs(2))
            .await
            .expect("fast probe");
        assert_eq!(result.provider_id, "fast");
        assert_eq!(result.active_dir.as_deref(), Some(Path::new("/tmp")));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn proc_pidinfo_reads_this_process_cwd() {
        let expected = std::env::current_dir().unwrap();
        let actual = cwd_from_proc_pidinfo(std::process::id() as i32).expect("proc_pidinfo cwd");
        assert!(actual.is_dir());
        assert_eq!(
            fs::canonicalize(&actual).unwrap(),
            fs::canonicalize(&expected).unwrap(),
            "proc_pidinfo returned {actual:?}, current_dir is {expected:?}"
        );
    }

    #[test]
    fn linux_terminals_match_and_proc_children_parse() {
        let registry = ContextProviderRegistry::with_defaults();
        for bundle in [
            "org.gnome.Terminal",
            "org.kde.konsole",
            "org.wezfurlong.wezterm",
            "io.alacritty.Alacritty",
        ] {
            assert_eq!(
                registry.matching_provider_id(&app_ref(Some(bundle), None)),
                Some("terminal"),
                "{bundle}"
            );
        }
        for name in [
            "GNOME Terminal",
            "gnome-terminal",
            "Konsole",
            "konsole",
            "wezterm",
            "ghostty",
            "alacritty",
        ] {
            assert_eq!(
                registry.matching_provider_id(&app_ref(None, Some(name))),
                Some("terminal"),
                "{name}"
            );
        }
        assert_eq!(
            parse_proc_children_file("  15 16\n42\n0\n"),
            vec![15, 16, 42]
        );
        assert!(parse_proc_children_file("").is_empty());
        assert_eq!(proc_comm_name(" zsh\n").as_deref(), Some("zsh"));
        assert!(proc_comm_name(" \n").is_none());
    }

    #[test]
    fn root_cwd_is_kept_only_for_a_real_shell() {
        assert!(accept_directory(PathBuf::from("/"), true).is_some());
        assert!(accept_directory(PathBuf::from("/"), false).is_none());
        assert!(accept_directory(PathBuf::from(""), true).is_none());
        let missing = PathBuf::from("/this/spark/context/directory/does/not/exist");
        assert!(accept_directory(missing, true).is_none());
    }

    #[test]
    fn document_path_sets_selection_or_directory() {
        let root = TempTree::new("doc");
        fs::write(root.path().join("package.json"), b"{}\n").unwrap();
        let nested = root.path().join("src");
        fs::create_dir_all(&nested).unwrap();
        let file = nested.join("main.ts");
        fs::write(&file, b"export {}\n").unwrap();
        let app = app_ref(Some("com.microsoft.VSCode"), Some("Code"));
        let file_ctx = context_from_document(EDITOR_ID, &app, &file).unwrap();
        assert_eq!(file_ctx.selected_files, vec![file]);
        assert_eq!(file_ctx.active_dir.as_deref(), Some(root.path()));
        let dir_ctx = context_from_document(FILE_MANAGER_ID, &app, root.path()).unwrap();
        assert_eq!(dir_ctx.active_dir.as_deref(), Some(root.path()));
        assert!(dir_ctx.selected_files.is_empty());
        assert_eq!(dir_ctx.provider_id, FILE_MANAGER_ID);
    }
}
