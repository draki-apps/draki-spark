//! Live directory browse and cancellable filename search.
//!
//! Filename search (`mdfind` or a bounded walk) keeps a short-lived in-memory cache.
//! Directory browsing stays uncached so creates and deletes show up immediately.

use std::collections::VecDeque;
use std::future::poll_fn;
use std::io::Read;
use std::path::{Component, Path, PathBuf};
use std::pin::Pin;
use std::sync::{Arc, Mutex, OnceLock};
use std::task::Poll;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tokio::io::{AsyncRead, ReadBuf};
use tokio_util::sync::CancellationToken;

use crate::model::{ItemAction, ItemKind, NamedAction, SearchItem, TriggerBadge, TriggerKind};
use crate::pinyin::{MatchClass, MatchMode};

const MAX_WALK_DEPTH: u8 = 6;
const MAX_WALK_VISITS: usize = 8_000;
const MAX_PREVIEW_BYTES: usize = 32 * 1024;
const MAX_PREVIEW_LINES: usize = 180;
const MAX_PREVIEW_DIR_ENTRIES: usize = 60;
const SEARCH_CACHE_TTL: Duration = Duration::from_secs(25);
const SEARCH_CACHE_CAPACITY: usize = 64;
const PINYIN_INDEX_TTL: Duration = Duration::from_secs(60);
const PINYIN_HOT_LIMIT: usize = 4_000;
const PINYIN_FULL_LIMIT: usize = 20_000;
const PINYIN_HOT_DEPTH: u8 = 4;
const PINYIN_HOME_DEPTH: u8 = 2;

#[cfg(test)]
static CANCEL_WALK_AFTER_VISITS: std::sync::atomic::AtomicUsize =
    std::sync::atomic::AtomicUsize::new(usize::MAX);

/// One child row inside a folder preview pane.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreviewDirEntry {
    pub name: String,
    pub path: String,
    pub is_dir: bool,
    pub meta: String,
}

/// Bounded preview payload for a file (with syntax-highlight Markdown) or directory listing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct FilePreview {
    pub path: String,
    pub name: String,
    pub kind: String,
    pub language: String,
    pub summary: String,
    pub markdown: String,
    pub entries: Vec<PreviewDirEntry>,
    pub truncated: bool,
    /// Original raster path, or a cached PNG thumbnail for GPUI.
    #[serde(default)]
    pub image_path: String,
    #[serde(default)]
    pub width: u32,
    #[serde(default)]
    pub height: u32,
    /// 1-based PDF page. `0` for every other preview kind.
    #[serde(default)]
    pub page: u32,
    /// PDF page count. `0` for every other preview kind.
    #[serde(default)]
    pub page_count: u32,
    /// Video or audio duration in milliseconds. `0` when unknown.
    #[serde(default)]
    pub duration_ms: u64,
}

/// Maps a file's name or extension to a syntax-highlighter language identifier.
pub fn detect_language(path: &Path) -> &'static str {
    if let Some(file_name) = path.file_name().and_then(|n| n.to_str()) {
        match file_name.to_ascii_lowercase().as_str() {
            "dockerfile" | "containerfile" => return "dockerfile",
            "makefile" | "gnumakefile" | "justfile" => return "makefile",
            "cargo.lock" | "cargo.toml" | "mise.toml" | "pyproject.toml" => return "toml",
            "cmakelists.txt" => return "cmake",
            ".gitignore" | ".dockerignore" | ".env" => return "ini",
            _ => {}
        }
    }
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase());
    match ext.as_deref() {
        Some("rs") => "rust",
        Some("ts" | "mts" | "cts") => "typescript",
        Some("tsx") => "tsx",
        Some("js" | "mjs" | "cjs") => "javascript",
        Some("jsx") => "jsx",
        Some("py" | "pyi") => "python",
        Some("go") => "go",
        Some("c" | "h") => "c",
        Some("cc" | "cpp" | "cxx" | "hpp" | "hxx") => "cpp",
        Some("cs") => "csharp",
        Some("java") => "java",
        Some("kt" | "kts") => "kotlin",
        Some("swift") => "swift",
        Some("rb") => "ruby",
        Some("php") => "php",
        Some("lua") => "lua",
        Some("zig") => "zig",
        Some("json" | "jsonc") => "json",
        Some("yaml" | "yml") => "yaml",
        Some("toml") => "toml",
        Some("xml" | "svg" | "plist") => "xml",
        Some("html" | "htm") => "html",
        Some("css") => "css",
        Some("scss" | "sass") => "scss",
        Some("sql") => "sql",
        Some("sh" | "bash" | "zsh" | "fish") => "bash",
        Some("ps1") => "powershell",
        Some("md" | "markdown" | "mdx") => "markdown",
        Some("diff" | "patch") => "diff",
        Some("ini" | "cfg" | "conf" | "env") => "ini",
        Some("proto") => "protobuf",
        Some("graphql" | "gql") => "graphql",
        Some("nix") => "nix",
        Some("wit") => "rust",
        Some("feature") => "gherkin",
        _ => "text",
    }
}

/// Computes a bounded preview for `path` (folder listing, rich preview, or text).
///
/// PDF previews use page 1. See [`preview_path_page`].
pub fn preview_path(path: &Path) -> FilePreview {
    preview_path_page(path, 1)
}

/// Like [`preview_path`], selecting a 1-based PDF page.
///
/// Non-PDF files ignore `page`. Values outside `1..=page_count` are clamped.
pub fn preview_path_page(path: &Path, page: u32) -> FilePreview {
    let display_path = path.to_string_lossy().into_owned();
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| display_path.clone());

    let metadata = match std::fs::metadata(path) {
        Ok(meta) => meta,
        Err(err) => {
            return FilePreview {
                path: display_path,
                name,
                kind: "error".to_string(),
                language: String::new(),
                summary: format!("Unable to read path: {err}"),
                markdown: String::new(),
                entries: Vec::new(),
                truncated: false,
                ..Default::default()
            };
        }
    };

    if metadata.is_dir() {
        return preview_directory(path, display_path, name);
    }

    if let Some(preview) = crate::file_preview::preview_rich(
        path,
        display_path.clone(),
        name.clone(),
        metadata.len(),
        page,
    ) {
        return preview;
    }

    preview_file(path, display_path, name, metadata.len())
}

/// Async cancellable wrapper around [`preview_path`] that keeps file I/O off the UI thread.
pub async fn preview_path_async(path: PathBuf, cancel: CancellationToken) -> Option<FilePreview> {
    preview_path_page_async(path, 1, cancel).await
}

/// Async cancellable wrapper around [`preview_path_page`].
///
/// Cancellation is checked before the blocking read starts. An in-flight preview on the
/// blocking pool is not aborted, but a cancelled token returns `None` instead of waiting.
pub async fn preview_path_page_async(
    path: PathBuf,
    page: u32,
    cancel: CancellationToken,
) -> Option<FilePreview> {
    if cancel.is_cancelled() {
        return None;
    }
    let task = tokio::task::spawn_blocking(move || preview_path_page(&path, page));
    tokio::select! {
        biased;
        _ = cancel.cancelled() => None,
        joined = task => joined.ok(),
    }
}

fn preview_directory(path: &Path, display_path: String, name: String) -> FilePreview {
    let read_dir = match std::fs::read_dir(path) {
        Ok(iter) => iter,
        Err(err) => {
            return FilePreview {
                path: display_path,
                name,
                kind: "error".to_string(),
                language: String::new(),
                summary: format!("Cannot list directory: {err}"),
                markdown: String::new(),
                entries: Vec::new(),
                truncated: false,
                ..Default::default()
            };
        }
    };

    let mut all_entries: Vec<PreviewDirEntry> = Vec::new();
    for entry in read_dir.flatten() {
        let child_name = entry.file_name().to_string_lossy().into_owned();
        if child_name.starts_with('.') {
            continue;
        }
        let child_path = entry.path();
        let meta_info = std::fs::metadata(&child_path).ok();
        let is_dir = meta_info.as_ref().is_some_and(std::fs::Metadata::is_dir);
        let meta = if is_dir {
            "Folder".to_string()
        } else if let Some(m) = meta_info {
            format_byte_size(m.len())
        } else {
            String::new()
        };
        all_entries.push(PreviewDirEntry {
            name: child_name,
            path: child_path.to_string_lossy().into_owned(),
            is_dir,
            meta,
        });
    }

    all_entries.sort_by(|left, right| {
        right.is_dir.cmp(&left.is_dir).then_with(|| {
            left.name
                .to_ascii_lowercase()
                .cmp(&right.name.to_ascii_lowercase())
        })
    });

    let total = all_entries.len();
    let truncated = total > MAX_PREVIEW_DIR_ENTRIES;
    all_entries.truncate(MAX_PREVIEW_DIR_ENTRIES);

    let dir_count = all_entries.iter().filter(|e| e.is_dir).count();
    let file_count = all_entries.len().saturating_sub(dir_count);
    let summary = if total == 0 {
        "Empty folder".to_string()
    } else if truncated {
        format!("{total} items (showing first {MAX_PREVIEW_DIR_ENTRIES})")
    } else {
        format!("{total} items · {dir_count} folders, {file_count} files")
    };

    FilePreview {
        path: display_path,
        name,
        kind: "directory".to_string(),
        language: "directory".to_string(),
        summary,
        markdown: String::new(),
        entries: all_entries,
        truncated,
        ..Default::default()
    }
}

fn preview_file(path: &Path, display_path: String, name: String, total_bytes: u64) -> FilePreview {
    let mut file = match std::fs::File::open(path) {
        Ok(file) => file,
        Err(err) => {
            return FilePreview {
                path: display_path,
                name,
                kind: "error".to_string(),
                language: String::new(),
                summary: format!("Cannot open file: {err}"),
                markdown: String::new(),
                entries: Vec::new(),
                truncated: false,
                ..Default::default()
            };
        }
    };

    let mut buffer = Vec::with_capacity(MAX_PREVIEW_BYTES.min(total_bytes as usize) + 1);
    let mut reader = (&mut file).take((MAX_PREVIEW_BYTES + 1) as u64);
    if let Err(err) = reader.read_to_end(&mut buffer) {
        return FilePreview {
            path: display_path,
            name,
            kind: "error".to_string(),
            language: String::new(),
            summary: format!("Failed to read file: {err}"),
            markdown: String::new(),
            entries: Vec::new(),
            truncated: false,
            ..Default::default()
        };
    }

    let mut truncated = buffer.len() > MAX_PREVIEW_BYTES || total_bytes > MAX_PREVIEW_BYTES as u64;
    if buffer.len() > MAX_PREVIEW_BYTES {
        buffer.truncate(MAX_PREVIEW_BYTES);
    }

    let probe_len = buffer.len().min(8 * 1024);
    if buffer[..probe_len].contains(&0) {
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| format!(".{e}"))
            .unwrap_or_else(|| "binary".to_string());
        return FilePreview {
            path: display_path,
            name,
            kind: "binary".to_string(),
            language: ext.clone(),
            summary: format!("Binary file · {} · {ext}", format_byte_size(total_bytes)),
            markdown: String::new(),
            entries: Vec::new(),
            truncated: false,
            ..Default::default()
        };
    }

    let raw_text = String::from_utf8_lossy(&buffer);
    let mut lines: Vec<&str> = Vec::with_capacity(MAX_PREVIEW_LINES);
    for (idx, line) in raw_text.lines().enumerate() {
        if idx >= MAX_PREVIEW_LINES {
            truncated = true;
            break;
        }
        lines.push(line);
    }
    let snippet = lines.join("\n");
    let language = detect_language(path).to_string();
    let line_count = lines.len();
    let size_label = format_byte_size(total_bytes);

    if language == "markdown" {
        return FilePreview {
            path: display_path,
            name,
            kind: "markdown".to_string(),
            language,
            summary: format!("Markdown · {size_label} · {line_count} lines"),
            markdown: snippet,
            entries: Vec::new(),
            truncated,
            ..Default::default()
        };
    }

    let fence = safe_code_fence(&snippet);
    let lang_tag = if language == "text" {
        ""
    } else {
        language.as_str()
    };
    let markdown = format!("{fence}{lang_tag}\n{snippet}\n{fence}");
    let lang_display = language.to_ascii_uppercase();
    let summary = format!("{lang_display} · {size_label} · {line_count} lines");

    FilePreview {
        path: display_path,
        name,
        kind: "code".to_string(),
        language,
        summary,
        markdown,
        entries: Vec::new(),
        truncated,
        ..Default::default()
    }
}

fn safe_code_fence(text: &str) -> String {
    let mut max_run = 2usize;
    let mut current = 0usize;
    for ch in text.chars() {
        if ch == '`' {
            current += 1;
            if current > max_run {
                max_run = current;
            }
        } else {
            current = 0;
        }
    }
    "`".repeat(max_run + 1)
}

pub(crate) fn format_byte_size(bytes: u64) -> String {
    const KB: u64 = 1024;
    const MB: u64 = 1024 * 1024;
    const GB: u64 = 1024 * 1024 * 1024;
    if bytes >= GB {
        format!("{:.1} GB", bytes as f64 / GB as f64)
    } else if bytes >= MB {
        format!("{:.1} MB", bytes as f64 / MB as f64)
    } else if bytes >= KB {
        format!("{:.1} KB", bytes as f64 / KB as f64)
    } else {
        format!("{bytes} B")
    }
}

/// Replaces a home-directory prefix with `~`.
pub fn shorten_home_path(path: &str) -> String {
    let Some(home) = dirs::home_dir() else {
        return path.to_string();
    };
    let input = Path::new(path);
    if input == home {
        return "~".to_string();
    }
    match input.strip_prefix(&home) {
        Ok(rest) => {
            let rel = rest.to_string_lossy().replace('\\', "/");
            let rel = rel.trim_matches('/');
            if rel.is_empty() {
                "~".to_string()
            } else {
                format!("~/{rel}")
            }
        }
        Err(_) => path.to_string(),
    }
}

/// True when the trimmed query starts a filesystem browse (`/` or `~`).
pub fn is_path_browse_query(raw: &str) -> bool {
    let trimmed = raw.trim();
    trimmed.starts_with('/') || trimmed.starts_with('~')
}

/// Lists one directory level for a `/` or `~` query.
pub fn browse_path(raw: &str, limit: usize) -> (TriggerBadge, Vec<SearchItem>) {
    browse_path_with_pin(raw, limit, None)
}

/// Like [`browse_path`], but keeps `pin_path` when it is a hidden child or would be
/// truncated by `limit`. Existing callers keep the unpinned signature.
pub fn browse_path_with_pin(
    raw: &str,
    limit: usize,
    pin_path: Option<&Path>,
) -> (TriggerBadge, Vec<SearchItem>) {
    let trimmed = raw.trim();
    let keyword = if trimmed.starts_with('~') { "~" } else { "/" };
    let badge = files_badge(keyword);
    if trimmed.is_empty() || limit == 0 {
        return (badge, Vec::new());
    }
    let (directory, prefix, show_hidden) = browse_target(trimmed);
    let items = list_directory(&directory, &prefix, show_hidden, limit, pin_path);
    (badge, items)
}

/// True when two filesystem paths name the same entry, ignoring a trailing slash.
pub fn equivalent_paths(left: &str, right: &str) -> bool {
    fn key(raw: &str) -> String {
        let trimmed = raw.trim();
        if trimmed == "/" {
            return "/".to_string();
        }
        trimmed.trim_end_matches(['/', '\\']).to_string()
    }
    let left_key = key(left);
    let right_key = key(right);
    if left_key == right_key {
        return true;
    }
    match (
        std::fs::canonicalize(&left_key),
        std::fs::canonicalize(&right_key),
    ) {
        (Ok(left), Ok(right)) => left == right,
        _ => false,
    }
}

/// Searches file names under the home directory without blocking the runtime.
pub async fn search_files(query: &str, limit: usize, cancel: CancellationToken) -> Vec<SearchItem> {
    let Some(home) = dirs::home_dir() else {
        return Vec::new();
    };
    search_file_names(&home, query, limit, cancel, true).await
}

/// Drops cached filename-search results so later queries read the filesystem again.
pub fn clear_search_cache() {
    lock_file_search_cache().entries.clear();
}

async fn search_file_names(
    root: &Path,
    query: &str,
    limit: usize,
    cancel: CancellationToken,
    use_spotlight: bool,
) -> Vec<SearchItem> {
    let trimmed = query.trim();
    if trimmed.is_empty() || limit == 0 || cancel.is_cancelled() {
        return Vec::new();
    }
    let normalized = trimmed.to_lowercase();
    if let Some(hit) = cached_file_names(root, &normalized, limit) {
        return hit;
    }
    // Pinyin hits are merged before the TTL cache write. A cancelled query returns
    // below without storing, so a partial Spotlight or walk result cannot stick.
    let items = if use_spotlight && cfg!(target_os = "macos") {
        search_with_spotlight(root, trimmed, limit, &cancel).await
    } else {
        walk_files(root, trimmed, limit, &cancel).await
    };
    if cancel.is_cancelled() {
        return items;
    }
    store_file_names(root, &normalized, limit, &items);
    items
}

async fn search_with_spotlight(
    root: &Path,
    query: &str,
    limit: usize,
    cancel: &CancellationToken,
) -> Vec<SearchItem> {
    let scan = if is_pinyin_index_query(query) {
        let root = root.to_path_buf();
        let query = query.to_string();
        let cancel = cancel.clone();
        Some(tokio::task::spawn_blocking(move || {
            pinyin_index_hits(&root, &query, limit, &cancel)
        }))
    } else {
        None
    };
    let literal = match mdfind_search(root, query, limit, cancel).await {
        Some(found) => found,
        None if cancel.is_cancelled() => {
            if let Some(scan) = scan {
                scan.abort();
            }
            return Vec::new();
        }
        None => {
            if let Some(scan) = scan {
                scan.abort();
            }
            return walk_files(root, query, limit, cancel).await;
        }
    };
    if cancel.is_cancelled() {
        if let Some(scan) = scan {
            scan.abort();
        }
        return literal;
    }
    let extra = match scan {
        Some(scan) => scan.await.unwrap_or_default(),
        None => Vec::new(),
    };
    if cancel.is_cancelled() {
        return literal;
    }
    merge_search_items(literal, extra, limit)
}

fn merge_search_items(
    mut literal: Vec<SearchItem>,
    extra: Vec<SearchItem>,
    limit: usize,
) -> Vec<SearchItem> {
    literal.extend(extra);
    literal.sort_by(|left, right| {
        right
            .score
            .cmp(&left.score)
            .then_with(|| left.title.cmp(&right.title))
            .then_with(|| left.id.cmp(&right.id))
    });
    let mut seen = std::collections::HashSet::new();
    literal.retain(|item| seen.insert(item.id.clone()));
    if literal.len() > limit {
        literal.truncate(limit);
    }
    literal
}

async fn walk_files(
    root: &Path,
    query: &str,
    limit: usize,
    cancel: &CancellationToken,
) -> Vec<SearchItem> {
    let root = root.to_path_buf();
    let query = query.to_string();
    let cancel = cancel.clone();
    tokio::task::spawn_blocking(move || walk_blocking(&root, &query, limit, &cancel))
        .await
        .unwrap_or_default()
}

fn cached_file_names(root: &Path, query: &str, limit: usize) -> Option<Vec<SearchItem>> {
    lock_file_search_cache().get(root, query, limit, Instant::now())
}

fn store_file_names(root: &Path, query: &str, limit: usize, items: &[SearchItem]) {
    lock_file_search_cache().insert(
        root.to_path_buf(),
        query.to_string(),
        limit,
        items.to_vec(),
        Instant::now(),
    );
}

fn lock_file_search_cache() -> std::sync::MutexGuard<'static, FileSearchCache> {
    file_search_cache()
        .lock()
        .unwrap_or_else(|err| err.into_inner())
}

fn file_search_cache() -> &'static Mutex<FileSearchCache> {
    static CACHE: OnceLock<Mutex<FileSearchCache>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(FileSearchCache::default()))
}

#[derive(Default)]
struct FileSearchCache {
    entries: VecDeque<CachedFileSearch>,
}

struct CachedFileSearch {
    root: PathBuf,
    query: String,
    limit: usize,
    items: Vec<SearchItem>,
    stored_at: Instant,
}

impl CachedFileSearch {
    fn matches(&self, root: &Path, query: &str, limit: usize) -> bool {
        self.limit == limit && self.query == query && self.root == root
    }

    fn fresh(&self, now: Instant) -> bool {
        now.saturating_duration_since(self.stored_at) < SEARCH_CACHE_TTL
    }
}

impl FileSearchCache {
    fn get(
        &mut self,
        root: &Path,
        query: &str,
        limit: usize,
        now: Instant,
    ) -> Option<Vec<SearchItem>> {
        self.purge_expired(now);
        let position = self.position(root, query, limit)?;
        Some(self.entries[position].items.clone())
    }

    fn insert(
        &mut self,
        root: PathBuf,
        query: String,
        limit: usize,
        items: Vec<SearchItem>,
        now: Instant,
    ) {
        self.purge_expired(now);
        if let Some(position) = self.position(&root, &query, limit) {
            self.entries.remove(position);
        }
        while self.entries.len() >= SEARCH_CACHE_CAPACITY {
            self.entries.pop_front();
        }
        self.entries.push_back(CachedFileSearch {
            root,
            query,
            limit,
            items,
            stored_at: now,
        });
    }

    fn purge_expired(&mut self, now: Instant) {
        self.entries.retain(|entry| entry.fresh(now));
    }

    fn position(&self, root: &Path, query: &str, limit: usize) -> Option<usize> {
        self.entries
            .iter()
            .position(|entry| entry.matches(root, query, limit))
    }
}

fn files_badge(keyword: &str) -> TriggerBadge {
    TriggerBadge {
        kind: TriggerKind::Files,
        keyword: keyword.to_string(),
        label: "Files".to_string(),
        icon_key: "folder".to_string(),
        accent_hex: "#0A84FF".to_string(),
        placeholder: "Search files".to_string(),
    }
}

fn browse_target(raw: &str) -> (PathBuf, String, bool) {
    let expanded = expand_home(raw);
    if raw == "~" || raw.ends_with('/') {
        return (normalize_lexical(&expanded), String::new(), false);
    }
    let (parent, prefix) = split_final_component(&expanded);
    let show_hidden = prefix.starts_with('.');
    (parent, prefix, show_hidden)
}

fn split_final_component(expanded: &Path) -> (PathBuf, String) {
    // `Path::components` drops a trailing `.`, which is exactly the hidden-file prefix.
    let text = expanded.to_string_lossy();
    let Some((parent, name)) = text.rsplit_once('/') else {
        return (PathBuf::from("."), text.into_owned());
    };
    let parent = if parent.is_empty() { "/" } else { parent };
    (normalize_lexical(Path::new(parent)), name.to_string())
}

fn expand_home(raw: &str) -> PathBuf {
    if raw == "~" {
        return dirs::home_dir().unwrap_or_else(|| PathBuf::from("~"));
    }
    if let Some(rest) = raw.strip_prefix("~/")
        && let Some(home) = dirs::home_dir()
    {
        return home.join(rest);
    }
    PathBuf::from(raw)
}

fn normalize_lexical(path: &Path) -> PathBuf {
    let mut normalized = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => match normalized.components().next_back() {
                Some(Component::Normal(_)) => {
                    normalized.pop();
                }
                Some(Component::ParentDir) | None => normalized.push(".."),
                Some(Component::CurDir | Component::RootDir | Component::Prefix(_)) => {}
            },
            other => normalized.push(other.as_os_str()),
        }
    }
    if normalized.as_os_str().is_empty() {
        PathBuf::from(".")
    } else {
        normalized
    }
}

fn list_directory(
    dir: &Path,
    prefix: &str,
    show_hidden: bool,
    limit: usize,
    pin_path: Option<&Path>,
) -> Vec<SearchItem> {
    let Ok(read) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let needle = prefix.to_lowercase();
    let pin_keys = pin_match_keys(pin_path);
    if needle.is_empty() {
        let mut found = Vec::new();
        for entry in read.flatten() {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if name == "." || name == ".." {
                continue;
            }
            let path = entry.path();
            let pinned = path_matches_pin(&path, &pin_keys);
            let hidden = name.starts_with('.');
            if hidden && !show_hidden && !pinned {
                continue;
            }
            let is_dir = path.is_dir();
            found.push((name.into_owned(), path, is_dir));
        }
        found.sort_by(|left, right| {
            right.2.cmp(&left.2).then_with(|| {
                left.0
                    .to_lowercase()
                    .cmp(&right.0.to_lowercase())
                    .then_with(|| left.0.cmp(&right.0))
            })
        });
        retain_limit_with_pin(&mut found, limit, |entry| {
            path_matches_pin(&entry.1, &pin_keys)
        });
        return score_paths(found);
    }
    let mut ranked = Vec::new();
    for entry in read.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name == "." || name == ".." {
            continue;
        }
        let path = entry.path();
        let pinned = path_matches_pin(&path, &pin_keys);
        let hidden = name.starts_with('.');
        if hidden && !show_hidden && !pinned {
            continue;
        }
        let name = name.into_owned();
        let Some(class) = crate::pinyin::match_name(&name, &needle, MatchMode::Browse) else {
            continue;
        };
        let is_dir = path.is_dir();
        ranked.push(ScoredName {
            class,
            name,
            path,
            is_dir,
        });
    }
    rank_scored_with_pin(ranked, limit, &pin_keys)
}

fn pin_match_keys(pin_path: Option<&Path>) -> Vec<PathBuf> {
    let Some(pin_path) = pin_path else {
        return Vec::new();
    };
    let mut keys = vec![normalize_compare_key(pin_path)];
    if let Ok(canonical) = std::fs::canonicalize(pin_path) {
        let key = normalize_compare_key(&canonical);
        if key != keys[0] {
            keys.push(key);
        }
    }
    keys
}

fn normalize_compare_key(path: &Path) -> PathBuf {
    let lexical = normalize_lexical(path);
    let text = lexical.to_string_lossy();
    if text == "/" {
        return PathBuf::from("/");
    }
    PathBuf::from(text.trim_end_matches('/'))
}

fn path_matches_pin(path: &Path, keys: &[PathBuf]) -> bool {
    if keys.is_empty() {
        return false;
    }
    let key = normalize_compare_key(path);
    if keys.iter().any(|candidate| candidate == &key) {
        return true;
    }
    let Some(pin_name) = keys.first().and_then(|key| key.file_name()) else {
        return false;
    };
    if path.file_name() != Some(pin_name) {
        return false;
    }
    std::fs::canonicalize(path).ok().is_some_and(|canonical| {
        let key = normalize_compare_key(&canonical);
        keys.iter().any(|candidate| candidate == &key)
    })
}

fn retain_limit_with_pin<T>(items: &mut Vec<T>, limit: usize, mut is_pin: impl FnMut(&T) -> bool) {
    if limit == 0 {
        items.clear();
        return;
    }
    if items.len() <= limit {
        return;
    }
    if let Some(pin_index) = items.iter().position(&mut is_pin)
        && pin_index >= limit
    {
        items.swap(pin_index, limit);
        items.truncate(limit + 1);
        return;
    }
    items.truncate(limit);
}

struct ScoredName {
    class: MatchClass,
    name: String,
    path: PathBuf,
    is_dir: bool,
}

fn sort_scored(found: &mut [ScoredName]) {
    found.sort_by(|left, right| {
        left.class.cmp(&right.class).then_with(|| {
            right.is_dir.cmp(&left.is_dir).then_with(|| {
                left.name
                    .to_lowercase()
                    .cmp(&right.name.to_lowercase())
                    .then_with(|| left.name.cmp(&right.name))
                    .then_with(|| left.path.cmp(&right.path))
            })
        })
    });
}

fn rank_scored(found: Vec<ScoredName>, limit: usize) -> Vec<SearchItem> {
    rank_scored_with_pin(found, limit, &[])
}

fn rank_scored_with_pin(
    mut found: Vec<ScoredName>,
    limit: usize,
    pin_keys: &[PathBuf],
) -> Vec<SearchItem> {
    sort_scored(&mut found);
    retain_limit_with_pin(&mut found, limit, |item| {
        path_matches_pin(&item.path, pin_keys)
    });
    score_scored(found)
}

fn score_scored(found: Vec<ScoredName>) -> Vec<SearchItem> {
    found
        .into_iter()
        .enumerate()
        .map(|(index, item)| {
            let penalty = i64::try_from(index).unwrap_or(i64::MAX).min(699);
            let score = item.class.base() - penalty;
            let abs = item.path.to_string_lossy();
            file_item(&item.name, &abs, item.is_dir, score)
        })
        .collect()
}

fn score_paths(found: Vec<(String, PathBuf, bool)>) -> Vec<SearchItem> {
    let total = i64::try_from(found.len()).unwrap_or(i64::MAX);
    found
        .into_iter()
        .enumerate()
        .map(|(index, (name, path, is_dir))| {
            let abs = path.to_string_lossy().into_owned();
            let score = total - i64::try_from(index).unwrap_or(0);
            file_item(&name, &abs, is_dir, score)
        })
        .collect()
}

fn app_bundle_target(path: &str) -> Option<String> {
    let normalized = path.replace('\\', "/");
    let lower = normalized.to_ascii_lowercase();
    if lower.ends_with(".app") {
        return Some(path.to_string());
    }
    let marker = ".app/contents/macos/";
    let idx = lower.find(marker)?;
    Some(path[..idx + ".app".len()].to_string())
}

fn app_bundle_item(bundle: &str, score: i64) -> SearchItem {
    let title = crate::apps::bundle_display_name(Path::new(bundle)).unwrap_or_else(|| {
        Path::new(bundle)
            .file_stem()
            .map(|stem| stem.to_string_lossy().into_owned())
            .unwrap_or_else(|| bundle.to_string())
    });
    let shortened = shorten_home_path(bundle);
    SearchItem {
        id: format!("app:{bundle}"),
        title,
        subtitle: shortened.clone(),
        kind: ItemKind::Application,
        icon_key: "app".to_string(),
        path: Some(bundle.to_string()),
        preview_text: None,
        badge: None,
        autocomplete: Some(shortened),
        score,
        primary_action: ItemAction::OpenPath {
            path: bundle.to_string(),
        },
        secondary_actions: path_actions(bundle),

        control: None,
    }
}

fn file_item(name: &str, abs_path: &str, is_dir: bool, score: i64) -> SearchItem {
    if let Some(bundle) = app_bundle_target(abs_path) {
        return app_bundle_item(&bundle, score);
    }
    let shortened = shorten_home_path(abs_path);
    let autocomplete = if is_dir {
        Some(directory_autocomplete(&shortened))
    } else {
        Some(shortened.clone())
    };
    SearchItem {
        id: format!("{}:{abs_path}", if is_dir { "dir" } else { "file" }),
        title: name.to_string(),
        subtitle: shortened,
        kind: if is_dir {
            ItemKind::Directory
        } else {
            ItemKind::File
        },
        icon_key: if is_dir { "folder" } else { "file" }.to_string(),
        path: Some(abs_path.to_string()),
        preview_text: None,
        badge: None,
        autocomplete,
        score,
        primary_action: ItemAction::OpenPath {
            path: abs_path.to_string(),
        },
        secondary_actions: path_actions(abs_path),

        control: None,
    }
}

fn directory_autocomplete(shortened: &str) -> String {
    if shortened == "~" {
        "~/".to_string()
    } else if shortened.ends_with('/') {
        shortened.to_string()
    } else {
        format!("{shortened}/")
    }
}

fn path_actions(path: &str) -> Vec<NamedAction> {
    if app_bundle_target(path).is_some() {
        return bundle_path_actions(path);
    }
    let is_dir = Path::new(path).is_dir();
    let vscode = detected_vscode_app();
    path_actions_with_editors(path, is_dir, vscode.as_deref())
}

fn bundle_path_actions(path: &str) -> Vec<NamedAction> {
    vec![
        footer_action(
            "reveal-in-finder",
            "Reveal in Finder",
            "⌘R",
            "finder",
            ItemAction::RevealInFinder {
                path: path.to_owned(),
            },
        ),
        footer_action(
            "copy-path",
            "Copy Path",
            "⇧⌘C",
            "copy",
            ItemAction::CopyPath {
                path: path.to_owned(),
            },
        ),
    ]
}

pub(crate) fn path_actions_with_editors(
    path: &str,
    is_dir: bool,
    vscode_app: Option<&str>,
) -> Vec<NamedAction> {
    let mut actions = Vec::with_capacity(5);
    actions.push(footer_action(
        "reveal-in-finder",
        "Reveal in Finder",
        "⌘R",
        "finder",
        ItemAction::RevealInFinder {
            path: path.to_owned(),
        },
    ));
    let vscode = vscode_app.map(str::trim).filter(|app| !app.is_empty());
    let mut opened_terminal = false;
    if let Some(app) = vscode {
        actions.push(footer_action(
            "open-in-vscode",
            "Open in VS Code",
            String::new(),
            "vscode",
            ItemAction::OpenWithApp {
                path: path.to_owned(),
                app: app.to_owned(),
            },
        ));
    } else if is_dir {
        actions.push(terminal_action(path));
        opened_terminal = true;
    }
    let short = shorten_home_path(path);
    if short != path {
        push_slot(
            &mut actions,
            footer_action(
                "copy-path",
                "Copy Path",
                "⇧⌘C",
                "copy",
                ItemAction::CopyText { text: short },
            ),
        );
        push_slot(
            &mut actions,
            footer_action(
                "copy-absolute-path",
                "Copy Absolute Path",
                String::new(),
                "copy-absolute",
                ItemAction::CopyPath {
                    path: path.to_owned(),
                },
            ),
        );
    } else {
        push_slot(
            &mut actions,
            footer_action(
                "copy-path",
                "Copy Path",
                "⇧⌘C",
                "copy",
                ItemAction::CopyPath {
                    path: path.to_owned(),
                },
            ),
        );
    }
    push_slot(
        &mut actions,
        footer_action(
            "copy-name",
            "Copy Name",
            String::new(),
            "filename",
            ItemAction::CopyText {
                text: file_name_of(path),
            },
        ),
    );
    if is_dir && !opened_terminal {
        push_slot(&mut actions, terminal_action(path));
    }
    actions.truncate(5);
    actions
}

fn push_slot(actions: &mut Vec<NamedAction>, action: NamedAction) {
    if !(actions.len() < 5) {
        return;
    }
    actions.push(action);
}

fn terminal_action(path: &str) -> NamedAction {
    footer_action(
        "open-in-terminal",
        "Open in Terminal",
        String::new(),
        "terminal",
        ItemAction::OpenWithApp {
            path: path.to_owned(),
            app: terminal_app().to_owned(),
        },
    )
}

fn terminal_app() -> &'static str {
    if cfg!(target_os = "macos") {
        "/System/Applications/Utilities/Terminal.app"
    } else if cfg!(target_os = "windows") {
        "wt.exe"
    } else {
        "x-terminal-emulator"
    }
}

fn file_name_of(path: &str) -> String {
    Path::new(path)
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| path.to_owned())
}

fn footer_action(
    id: &str,
    label: &str,
    shortcut: impl Into<String>,
    icon_key: &str,
    action: ItemAction,
) -> NamedAction {
    NamedAction::new(id, label, shortcut, action).with_icon(icon_key)
}

fn detected_vscode_app() -> Option<String> {
    static CACHE: OnceLock<Option<String>> = OnceLock::new();
    CACHE.get_or_init(locate_vscode_app).clone()
}

fn locate_vscode_app() -> Option<String> {
    #[cfg(target_os = "macos")]
    {
        for candidate in macos_vscode_app_candidates() {
            if candidate.is_dir() {
                return Some(candidate.to_string_lossy().into_owned());
            }
        }
    }
    locate_code_cli()
}

#[cfg(target_os = "macos")]
fn macos_vscode_app_candidates() -> Vec<PathBuf> {
    let mut paths = vec![PathBuf::from("/Applications/Visual Studio Code.app")];
    if let Some(home) = dirs::home_dir() {
        paths.push(home.join("Applications/Visual Studio Code.app"));
    }
    paths
}

fn locate_code_cli() -> Option<String> {
    let path_var = std::env::var_os("PATH")?;
    for directory in std::env::split_paths(&path_var) {
        for name in code_cli_names() {
            let candidate = directory.join(name);
            if is_executable_file(&candidate) {
                return Some(candidate.to_string_lossy().into_owned());
            }
        }
    }
    None
}

fn code_cli_names() -> &'static [&'static str] {
    if cfg!(windows) {
        &["code.cmd", "code.exe", "code"]
    } else {
        &["code"]
    }
}

fn is_executable_file(path: &Path) -> bool {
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

fn walk_blocking(
    root: &Path,
    query: &str,
    limit: usize,
    cancel: &CancellationToken,
) -> Vec<SearchItem> {
    if query.is_empty() || limit == 0 || cancel.is_cancelled() {
        return Vec::new();
    }
    let mut queue = std::collections::VecDeque::from([(root.to_path_buf(), 0_u8)]);
    let mut found = Vec::new();
    let mut visited = 0_usize;
    while let Some((dir, depth)) = queue.pop_front() {
        if cancel.is_cancelled() || found.len() >= limit || visited >= MAX_WALK_VISITS {
            break;
        }
        let Ok(read) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in read.flatten() {
            visited += 1;
            #[cfg(test)]
            cancel_walk_if_testing(visited, cancel);
            if cancel.is_cancelled() || found.len() >= limit || visited > MAX_WALK_VISITS {
                break;
            }
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            let Ok(file_type) = entry.file_type() else {
                continue;
            };
            let is_symlink = file_type.is_symlink();
            let is_dir = file_type.is_dir();
            if let Some(class) = crate::pinyin::match_name(&name, query, MatchMode::Search) {
                found.push(ScoredName {
                    class,
                    name: name.clone(),
                    path: path.clone(),
                    is_dir,
                });
            }
            if is_dir && !is_symlink && depth + 1 < MAX_WALK_DEPTH && should_descend(&name) {
                queue.push_back((path, depth + 1));
            }
        }
    }
    rank_scored(found, limit)
}

#[cfg(test)]
fn cancel_walk_if_testing(visited: usize, cancel: &CancellationToken) {
    if !(visited >= CANCEL_WALK_AFTER_VISITS.load(std::sync::atomic::Ordering::Relaxed)) {
        return;
    }
    cancel.cancel();
}

fn should_descend(name: &str) -> bool {
    !name.eq_ignore_ascii_case("node_modules")
        && !name.eq_ignore_ascii_case("target")
        && !name.eq_ignore_ascii_case(".git")
}

async fn mdfind_search(
    home: &Path,
    query: &str,
    limit: usize,
    cancel: &CancellationToken,
) -> Option<Vec<SearchItem>> {
    if cancel.is_cancelled() {
        return Some(Vec::new());
    }
    let mut child = spawn_mdfind(home, query)?;
    let Some(stdout) = child.stdout.take() else {
        let _ = child.start_kill();
        let _ = child.wait().await;
        return None;
    };
    let reader = tokio::spawn(async move { read_stdout_lines(stdout, limit).await });
    let abort = reader.abort_handle();
    let joined = tokio::select! {
        biased;
        _ = cancel.cancelled() => {
            abort.abort();
            let _ = child.start_kill();
            let _ = child.wait().await;
            return Some(Vec::new());
        }
        joined = reader => joined,
    };
    let Ok(Ok(lines)) = joined else {
        let _ = child.start_kill();
        let _ = child.wait().await;
        return None;
    };
    let reached_limit = lines.len() >= limit;
    if reached_limit {
        let _ = child.start_kill();
    }
    let status = child.wait().await.ok()?;
    if !reached_limit && !status.success() {
        return None;
    }
    Some(classify_paths(lines, query, cancel).await)
}

fn spawn_mdfind(home: &Path, query: &str) -> Option<tokio::process::Child> {
    tokio::process::Command::new("mdfind")
        .arg("-onlyin")
        .arg(home)
        .arg("-name")
        .arg(query)
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .ok()
}

async fn read_stdout_lines(
    mut stdout: tokio::process::ChildStdout,
    limit: usize,
) -> std::io::Result<Vec<String>> {
    let mut pending = Vec::new();
    let mut lines = Vec::new();
    let mut storage = [0_u8; 8192];
    loop {
        if lines.len() >= limit {
            break;
        }
        let read = poll_fn(|cx| {
            let mut buffer = ReadBuf::new(&mut storage);
            match Pin::new(&mut stdout).poll_read(cx, &mut buffer) {
                Poll::Pending => Poll::Pending,
                Poll::Ready(Ok(())) => Poll::Ready(Ok(buffer.filled().len())),
                Poll::Ready(Err(err)) => Poll::Ready(Err(err)),
            }
        })
        .await?;
        if read == 0 {
            break;
        }
        pending.extend_from_slice(&storage[..read]);
        if drain_lines(&mut pending, &mut lines, limit) {
            break;
        }
    }
    if lines.len() < limit && !pending.is_empty() {
        if pending.last() == Some(&b'\r') {
            pending.pop();
        }
        if !pending.is_empty() {
            lines.push(String::from_utf8_lossy(&pending).into_owned());
        }
    }
    Ok(lines)
}

fn drain_lines(pending: &mut Vec<u8>, lines: &mut Vec<String>, limit: usize) -> bool {
    while lines.len() < limit {
        let Some(pos) = pending.iter().position(|byte| *byte == b'\n') else {
            return false;
        };
        let mut line: Vec<u8> = pending.drain(..=pos).collect();
        if line.last() == Some(&b'\n') {
            line.pop();
        }
        if line.last() == Some(&b'\r') {
            line.pop();
        }
        if line.is_empty() {
            continue;
        }
        lines.push(String::from_utf8_lossy(&line).into_owned());
    }
    true
}

async fn classify_paths(
    paths: Vec<String>,
    query: &str,
    cancel: &CancellationToken,
) -> Vec<SearchItem> {
    let cancel = cancel.clone();
    let query = query.to_string();
    tokio::task::spawn_blocking(move || {
        let mut found = Vec::new();
        for path in paths {
            if cancel.is_cancelled() {
                break;
            }
            let is_dir = Path::new(&path).is_dir();
            let name = Path::new(&path)
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| path.clone());
            let class = crate::pinyin::match_name(&name, &query, MatchMode::Search).unwrap_or(
                if query.bytes().all(|byte| byte.is_ascii()) {
                    MatchClass::LiteralSubstring
                } else {
                    MatchClass::HanSubstring
                },
            );
            found.push(ScoredName {
                class,
                name,
                path: PathBuf::from(path),
                is_dir,
            });
        }
        let limit = found.len();
        rank_scored(found, limit)
    })
    .await
    .unwrap_or_default()
}

fn is_pinyin_index_query(query: &str) -> bool {
    let query = query.trim();
    query.len() >= 2 && query.bytes().all(|byte| byte.is_ascii_alphabetic())
}

fn pinyin_index_hits(
    root: &Path,
    query: &str,
    limit: usize,
    cancel: &CancellationToken,
) -> Vec<SearchItem> {
    if limit == 0 || cancel.is_cancelled() || !is_pinyin_index_query(query) {
        return Vec::new();
    }
    let Some(snapshot) = snapshot_for(root, cancel) else {
        return Vec::new();
    };
    if cancel.is_cancelled() {
        return Vec::new();
    }
    hits_from_snapshot(&snapshot, query, limit, cancel)
}

fn snapshot_for(root: &Path, cancel: &CancellationToken) -> Option<Arc<PinyinSnapshot>> {
    let cached = {
        let state = lock_pinyin_index();
        state.snapshot.as_ref().and_then(|snapshot| {
            (snapshot.root == root).then(|| (Arc::clone(snapshot), snapshot.fresh()))
        })
    };
    if let Some((snapshot, fresh)) = cached {
        if !fresh {
            kick_pinyin_refresh(root.to_path_buf());
        }
        return Some(snapshot);
    }
    if cancel.is_cancelled() {
        return None;
    }
    let hot = Arc::new(build_snapshot(root, ScanKind::Hot, cancel)?);
    install_snapshot(Arc::clone(&hot), true);
    kick_pinyin_refresh(root.to_path_buf());
    Some(hot)
}

fn hits_from_snapshot(
    snapshot: &PinyinSnapshot,
    query: &str,
    limit: usize,
    cancel: &CancellationToken,
) -> Vec<SearchItem> {
    let mut found = Vec::new();
    for (index, entry) in snapshot.entries.iter().enumerate() {
        if index % 64 == 0 && cancel.is_cancelled() {
            return Vec::new();
        }
        let Some(class) = crate::pinyin::match_name(&entry.name, query, MatchMode::Search) else {
            continue;
        };
        if class == MatchClass::LiteralSubstring {
            continue;
        }
        found.push(ScoredName {
            class,
            name: entry.name.clone(),
            path: entry.path.clone(),
            is_dir: entry.is_dir,
        });
    }
    if cancel.is_cancelled() {
        return Vec::new();
    }
    sort_scored(&mut found);
    if found.len() > limit {
        found.truncate(limit);
    }
    found.retain(|item| item.path.exists());
    score_scored(found)
}

enum ScanKind {
    Hot,
    Full,
}

struct IndexedName {
    name: String,
    path: PathBuf,
    is_dir: bool,
}

struct PinyinSnapshot {
    root: PathBuf,
    built_at: Instant,
    entries: Vec<IndexedName>,
}

impl PinyinSnapshot {
    fn fresh(&self) -> bool {
        self.built_at.elapsed() < PINYIN_INDEX_TTL
    }
}

struct PinyinIndex {
    snapshot: Option<Arc<PinyinSnapshot>>,
    refreshing: bool,
}

fn pinyin_index() -> &'static Mutex<PinyinIndex> {
    static INDEX: OnceLock<Mutex<PinyinIndex>> = OnceLock::new();
    INDEX.get_or_init(|| {
        Mutex::new(PinyinIndex {
            snapshot: None,
            refreshing: false,
        })
    })
}

fn lock_pinyin_index() -> std::sync::MutexGuard<'static, PinyinIndex> {
    pinyin_index().lock().unwrap_or_else(|err| err.into_inner())
}

fn install_snapshot(snapshot: Arc<PinyinSnapshot>, replace_other_roots: bool) {
    let mut state = lock_pinyin_index();
    let replace = match &state.snapshot {
        None => true,
        Some(existing) => existing.root == snapshot.root || replace_other_roots,
    };
    if !(replace) {
        return;
    }
    state.snapshot = Some(snapshot);
}

fn kick_pinyin_refresh(root: PathBuf) {
    {
        let mut state = lock_pinyin_index();
        if state.refreshing {
            return;
        }
        state.refreshing = true;
    }
    let spawned = std::thread::Builder::new()
        .name("spark-pinyin-index".to_string())
        .spawn(move || {
            let built = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                build_snapshot(&root, ScanKind::Full, &CancellationToken::new())
            }));
            let mut state = lock_pinyin_index();
            if let Ok(Some(snapshot)) = built {
                let snapshot = Arc::new(snapshot);
                let replace = match &state.snapshot {
                    None => true,
                    Some(existing) => existing.root == snapshot.root,
                };
                if replace {
                    state.snapshot = Some(snapshot);
                }
            }
            state.refreshing = false;
        });
    if !(spawned.is_err()) {
        return;
    }
    lock_pinyin_index().refreshing = false;
}

fn build_snapshot(
    root: &Path,
    kind: ScanKind,
    cancel: &CancellationToken,
) -> Option<PinyinSnapshot> {
    if cancel.is_cancelled() {
        return None;
    }
    let mut entries = Vec::new();
    let cancelled = match kind {
        ScanKind::Hot => scan_common(root, &mut entries, cancel),
        ScanKind::Full => scan_home(root, &mut entries, cancel),
    };
    if cancelled || cancel.is_cancelled() {
        return None;
    }
    Some(PinyinSnapshot {
        root: root.to_path_buf(),
        built_at: Instant::now(),
        entries,
    })
}

fn scan_common(root: &Path, entries: &mut Vec<IndexedName>, cancel: &CancellationToken) -> bool {
    for name in ["Desktop", "Documents", "Downloads"] {
        if scan(
            &root.join(name),
            1,
            PINYIN_HOT_DEPTH,
            PINYIN_HOT_LIMIT,
            entries,
            cancel,
        ) {
            return true;
        }
    }
    false
}

fn scan_home(root: &Path, entries: &mut Vec<IndexedName>, cancel: &CancellationToken) -> bool {
    let Ok(read) = std::fs::read_dir(root) else {
        return false;
    };
    for entry in read.flatten() {
        if entries.len() >= PINYIN_FULL_LIMIT {
            return false;
        }
        if cancel.is_cancelled() {
            return true;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        if name == "." || name == ".." || index_excluded(&name) {
            continue;
        }
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        let path = entry.path();
        let is_dir = file_type.is_dir();
        let common = is_common_dir(&name);
        entries.push(IndexedName {
            name,
            path: path.clone(),
            is_dir,
        });
        if is_dir && !file_type.is_symlink() {
            let max_depth = if common {
                PINYIN_HOT_DEPTH
            } else {
                PINYIN_HOME_DEPTH
            };
            if scan(&path, 1, max_depth, PINYIN_FULL_LIMIT, entries, cancel) {
                return true;
            }
        }
    }
    false
}

fn scan(
    dir: &Path,
    level: u8,
    max_level: u8,
    cap: usize,
    entries: &mut Vec<IndexedName>,
    cancel: &CancellationToken,
) -> bool {
    if level > max_level {
        return false;
    }
    if cancel.is_cancelled() {
        return true;
    }
    let Ok(read) = std::fs::read_dir(dir) else {
        return false;
    };
    for entry in read.flatten() {
        if entries.len() >= cap {
            return false;
        }
        if cancel.is_cancelled() {
            return true;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        if name == "." || name == ".." || index_excluded(&name) {
            continue;
        }
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        let path = entry.path();
        let is_dir = file_type.is_dir();
        entries.push(IndexedName {
            name: name.clone(),
            path: path.clone(),
            is_dir,
        });
        if is_dir
            && !file_type.is_symlink()
            && level < max_level
            && scan(&path, level + 1, max_level, cap, entries, cancel)
        {
            return true;
        }
    }
    false
}

fn is_common_dir(name: &str) -> bool {
    matches!(name, "Desktop" | "Documents" | "Downloads")
}

fn index_excluded(name: &str) -> bool {
    name.starts_with('.')
        || matches!(
            name.to_ascii_lowercase().as_str(),
            "library" | "node_modules" | "target" | "applications"
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_path_actions(item: &SearchItem, path: &str) {
        assert_eq!(item.path.as_deref(), Some(path));
        assert_eq!(item.subtitle, shorten_home_path(path));
        assert!(matches!(
            &item.primary_action,
            ItemAction::OpenPath { path: action_path } if action_path == path
        ));
        assert!(item.secondary_actions.len() <= 5);
        assert!(
            item.secondary_actions
                .iter()
                .all(|action| !action.id.is_empty())
        );
        assert_eq!(item.secondary_actions[0].id, "reveal-in-finder");
        assert_eq!(item.secondary_actions[0].shortcut_hint, "⌘R");
        assert_eq!(
            item.secondary_actions[0].icon_key.as_deref(),
            Some("finder")
        );
        assert!(matches!(
            &item.secondary_actions[0].action,
            ItemAction::RevealInFinder { path: action_path } if action_path == path
        ));
        assert!(
            item.secondary_actions
                .iter()
                .any(|action| action.id == "copy-path")
        );
        assert!(
            item.secondary_actions
                .iter()
                .any(|action| action.id == "copy-name")
        );
        if !(item.kind == ItemKind::Directory) {
            return;
        }
        assert!(
            item.secondary_actions
                .iter()
                .any(|action| { action.id == "open-in-terminal" || action.id == "open-in-vscode" })
        );
    }

    fn action_ids(actions: &[NamedAction]) -> Vec<&str> {
        actions.iter().map(|action| action.id.as_str()).collect()
    }

    #[test]
    fn shortens_home_without_touching_neighbors() {
        let home = dirs::home_dir().unwrap();
        let home = home.to_string_lossy().into_owned();
        assert_eq!(shorten_home_path(&home), "~");
        assert_eq!(shorten_home_path(&format!("{home}/x")), "~/x");
        assert_eq!(shorten_home_path(&format!("{home}2")), format!("{home}2"));
        assert!(!is_path_browse_query("gg"));
        assert!(is_path_browse_query("  /tmp"));
        assert!(is_path_browse_query("~/Documents"));
        assert!(!is_path_browse_query("file"));
    }

    #[test]
    fn browse_sorts_dirs_first_hides_dotfiles_and_completes_slashes() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path();
        std::fs::create_dir(dir.join("zeta")).unwrap();
        std::fs::write(dir.join("aardvark.txt"), b"a").unwrap();
        std::fs::write(dir.join(".hidden"), b"h").unwrap();
        std::fs::write(dir.join(".secret"), b"s").unwrap();
        std::fs::write(dir.join("Hello.txt"), b"h").unwrap();

        let listing = format!("{}/", dir.display());
        let (badge, items) = browse_path(&listing, 10);
        assert_eq!(badge.kind, TriggerKind::Files);
        assert_eq!(badge.keyword, "/");
        assert_eq!(badge.icon_key, "folder");
        assert_eq!(badge.accent_hex, "#0A84FF");
        assert_eq!(badge.label, "Files");
        assert_eq!(badge.placeholder, "Search files");
        assert_eq!(items[0].title, "zeta");
        assert_eq!(items[0].kind, ItemKind::Directory);
        let zeta = dir.join("zeta");
        let zeta_path = zeta.to_string_lossy().into_owned();
        assert_path_actions(&items[0], &zeta_path);
        assert!(!items[0].path.as_deref().unwrap().ends_with('/'));
        assert!(items[0].autocomplete.as_deref().unwrap().ends_with('/'));
        assert!(items.iter().all(|item| item.title != ".hidden"));
        assert!(items.windows(2).all(|pair| pair[0].score > pair[1].score));

        let hidden = format!("{}/.", dir.display());
        let (_, items) = browse_path(&hidden, 10);
        assert!(items.iter().any(|item| item.title == ".hidden"));
        assert!(items.iter().any(|item| item.title == ".secret"));
        assert!(items.iter().all(|item| item.title != "aardvark.txt"));

        let filtered = format!("{}/.sec", dir.display());
        let (_, items) = browse_path(&filtered, 10);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].title, ".secret");

        let hello = format!("{}/hel", dir.display());
        let (_, items) = browse_path(&hello, 10);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].title, "Hello.txt");

        let (badge, items) = browse_path(&listing, 0);
        assert_eq!(badge.kind, TriggerKind::Files);
        assert!(items.is_empty());

        let (badge, items) = browse_path(&listing, 1);
        assert_eq!(badge.keyword, "/");
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].kind, ItemKind::Directory);
    }

    #[test]
    fn browse_normalizes_dot_segments_and_keeps_the_tilde_keyword() {
        let root = tempfile::tempdir().unwrap();
        std::fs::create_dir(root.path().join("sub")).unwrap();
        std::fs::write(root.path().join("top.txt"), b"t").unwrap();
        std::fs::write(root.path().join("sub").join("child.txt"), b"c").unwrap();
        let query = format!("{}/sub/../", root.path().display());
        let (_, items) = browse_path(&query, 20);
        assert!(items.iter().any(|item| item.title == "top.txt"));
        assert!(items.iter().all(|item| item.title != "child.txt"));

        let (badge, items) = browse_path("~", 1);
        assert_eq!(badge.keyword, "~");
        assert_eq!(badge.kind, TriggerKind::Files);
        if let Some(directory) = items.iter().find(|item| item.kind == ItemKind::Directory) {
            let autocomplete = directory.autocomplete.as_deref().unwrap();
            assert!(autocomplete.ends_with('/'));
            assert!(autocomplete.starts_with("~/") || autocomplete == "~/");
        }
    }

    #[cfg(unix)]
    #[test]
    fn browse_treats_symlink_directories_as_directories() {
        let root = tempfile::tempdir().unwrap();
        let real = root.path().join("real");
        std::fs::create_dir(&real).unwrap();
        std::os::unix::fs::symlink(&real, root.path().join("link")).unwrap();
        let query = format!("{}/", root.path().display());
        let (_, items) = browse_path(&query, 10);
        let link = items.iter().find(|item| item.title == "link").unwrap();
        assert_eq!(link.kind, ItemKind::Directory);
        assert!(link.autocomplete.as_deref().unwrap().ends_with('/'));
    }

    #[test]
    fn app_bundles_and_their_executables_use_display_name() {
        let _guard = cache_test_lock();
        let root = tempfile::tempdir().unwrap();
        let bundle = root.path().join("fastnet.app");
        let macos = bundle.join("Contents").join("MacOS");
        std::fs::create_dir_all(&macos).unwrap();
        std::fs::write(
            bundle.join("Contents").join("Info.plist"),
            r#"<?xml version="1.0" encoding="UTF-8"?>
<plist><dict>
<key>CFBundleDisplayName</key><string>FastNet</string>
<key>CFBundleName</key><string>fastnet</string>
<key>CFBundleIdentifier</key><string>com.fastnet.fast</string>
</dict></plist>"#,
        )
        .unwrap();
        std::fs::write(macos.join("fastnet"), b"bin").unwrap();
        std::fs::write(root.path().join("notes.txt"), b"n").unwrap();

        let token = CancellationToken::new();
        let apps = walk_blocking(root.path(), "fastnet", 10, &token);
        assert!(!apps.is_empty());
        assert!(apps.iter().all(|item| item.kind == ItemKind::Application));
        assert!(apps.iter().all(|item| item.title == "FastNet"));
        assert!(apps.iter().all(|item| item.icon_key == "app"));
        assert!(apps.iter().all(|item| item.badge.is_none()));
        let bundle_text = bundle.to_string_lossy().into_owned();
        assert!(
            apps.iter()
                .all(|item| item.path.as_deref() == Some(bundle_text.as_str()))
        );
        assert!(
            apps.iter()
                .all(|item| item.id == format!("app:{bundle_text}"))
        );

        let notes = walk_blocking(root.path(), "notes", 10, &token);
        assert_eq!(notes.len(), 1);
        assert_eq!(notes[0].kind, ItemKind::File);
        assert_eq!(notes[0].icon_key, "file");
    }

    #[test]
    fn walk_finds_files_without_following_skipped_directories() {
        let _guard = cache_test_lock();
        let root = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        std::fs::write(root.path().join("notes.txt"), b"n").unwrap();
        std::fs::create_dir_all(root.path().join("node_modules").join("pkg")).unwrap();
        std::fs::write(
            root.path()
                .join("node_modules")
                .join("pkg")
                .join("leftpad.js"),
            b"x",
        )
        .unwrap();
        std::fs::write(outside.path().join("secret.txt"), b"s").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(outside.path(), root.path().join("linked")).unwrap();

        let token = CancellationToken::new();
        let notes = walk_blocking(root.path(), "notes", 10, &token);
        assert_eq!(notes.len(), 1);
        assert!(notes[0].path.as_deref().unwrap().ends_with("notes.txt"));
        assert_eq!(notes[0].kind, ItemKind::File);
        assert_path_actions(&notes[0], notes[0].path.as_deref().unwrap());

        let hidden = walk_blocking(root.path(), "leftpad", 10, &token);
        assert!(hidden.is_empty());
        let secret = walk_blocking(root.path(), "secret", 10, &token);
        assert!(secret.is_empty());

        token.cancel();
        assert!(walk_blocking(root.path(), "notes", 10, &token).is_empty());
    }

    #[tokio::test]
    async fn cancelled_file_search_returns_empty() {
        let token = CancellationToken::new();
        token.cancel();
        let items = search_files("notes", 10, token).await;
        assert!(items.is_empty());
        let token = CancellationToken::new();
        assert!(search_files("   ", 10, token.clone()).await.is_empty());
        assert!(search_files("notes", 0, token).await.is_empty());
    }

    #[test]
    fn preview_directory_sorts_folders_first_and_hides_dotfiles() {
        let root = tempfile::tempdir().unwrap();
        std::fs::create_dir(root.path().join("src")).unwrap();
        std::fs::write(root.path().join("main.rs"), b"fn main() {}\n").unwrap();
        std::fs::write(root.path().join(".hidden"), b"secret").unwrap();

        let preview = preview_path(root.path());
        assert_eq!(preview.kind, "directory");
        assert_eq!(preview.entries.len(), 2);
        assert!(preview.entries[0].is_dir);
        assert_eq!(preview.entries[0].name, "src");
        assert!(!preview.entries[1].is_dir);
        assert_eq!(preview.entries[1].name, "main.rs");
        assert!(!preview.truncated);
    }

    #[test]
    fn preview_code_file_detects_language_and_escapes_backticks() {
        let root = tempfile::tempdir().unwrap();
        let rs_file = root.path().join("demo.rs");
        std::fs::write(&rs_file, "/// ```\nfn answer() -> u32 { 42 }\n").unwrap();

        let preview = preview_path(&rs_file);
        assert_eq!(preview.kind, "code");
        assert_eq!(preview.language, "rust");
        assert!(preview.markdown.starts_with("````rust\n"));
        assert!(preview.markdown.contains("fn answer() -> u32 { 42 }"));
        assert!(!preview.truncated);

        let md_file = root.path().join("notes.md");
        std::fs::write(&md_file, "# Hello\n\nBody").unwrap();
        let md_preview = preview_path(&md_file);
        assert_eq!(md_preview.kind, "markdown");
        assert_eq!(md_preview.markdown, "# Hello\n\nBody");

        let bin_file = root.path().join("image.bin");
        std::fs::write(&bin_file, [0x89, 0x50, 0x4E, 0x00, 0x01]).unwrap();
        let bin_preview = preview_path(&bin_file);
        assert_eq!(bin_preview.kind, "binary");
        assert!(bin_preview.markdown.is_empty());
    }

    #[tokio::test]
    async fn preview_handles_missing_paths_truncation_and_cancellation() {
        let root = tempfile::tempdir().unwrap();
        let missing = preview_path(&root.path().join("does-not-exist.rs"));
        assert_eq!(missing.kind, "error");

        let empty_dir = root.path().join("empty");
        std::fs::create_dir(&empty_dir).unwrap();
        let empty_preview = preview_path(&empty_dir);
        assert_eq!(empty_preview.kind, "directory");
        assert!(empty_preview.entries.is_empty());
        assert!(!empty_preview.truncated);

        let long_file = root.path().join("long.rs");
        let lines = (0..220)
            .map(|i| format!("let x_{i} = {i};"))
            .collect::<Vec<_>>()
            .join("\n");
        std::fs::write(&long_file, lines).unwrap();
        let long_preview = preview_path(&long_file);
        assert_eq!(long_preview.kind, "code");
        assert!(long_preview.truncated);

        let cancelled = CancellationToken::new();
        cancelled.cancel();
        assert!(preview_path_async(long_file, cancelled).await.is_none());
    }

    #[test]
    fn browse_path_with_pin_keeps_hidden_files_and_truncated_names() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path();
        std::fs::create_dir(dir.join("zeta")).unwrap();
        std::fs::write(dir.join(".env"), b"secret").unwrap();
        std::fs::write(dir.join(".other"), b"x").unwrap();
        for index in 0..20 {
            std::fs::write(dir.join(format!("file-{index:02}.txt")), b"x").unwrap();
        }
        let listing = format!("{}/", dir.display());
        let env = dir.join("nested").join("..").join(".env");
        let (_, items) = browse_path_with_pin(&listing, 16, Some(&env));
        assert!(
            items.iter().any(|item| item.title == ".env"),
            "pinned hidden files stay visible without a dot prefix"
        );
        assert!(items.iter().all(|item| item.title != ".other"));

        let late = dir.join("file-19.txt");
        let (_, items) = browse_path_with_pin(&listing, 1, Some(&late));
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].title, "zeta");
        assert_eq!(items[1].title, "file-19.txt");
        assert!(equivalent_paths(
            items[1].path.as_deref().unwrap(),
            late.to_str().unwrap()
        ));
    }

    #[test]
    fn browse_path_is_not_cached_across_directory_changes() {
        let root = tempfile::tempdir().unwrap();
        let file = root.path().join("live.txt");
        std::fs::write(&file, b"a").unwrap();
        let listing = format!("{}/", root.path().display());
        let (_, items) = browse_path(&listing, 10);
        assert!(items.iter().any(|item| item.title == "live.txt"));
        std::fs::remove_file(&file).unwrap();
        let (_, items) = browse_path(&listing, 10);
        assert!(items.iter().all(|item| item.title != "live.txt"));
    }

    #[test]
    fn search_cache_expires_and_evicts_the_oldest_key() {
        let mut cache = FileSearchCache::default();
        let root = PathBuf::from("/cache/root");
        let now = Instant::now();
        cache.insert(
            root.clone(),
            "alpha".into(),
            4,
            vec![file_item("alpha", "alpha", false, 1)],
            now,
        );
        assert_eq!(cache.get(&root, "alpha", 4, now).unwrap().len(), 1);
        assert!(cache.get(&root, "alpha", 3, now).is_none());
        assert!(
            cache
                .get(&root, "alpha", 4, now + SEARCH_CACHE_TTL)
                .is_none()
        );

        let other = PathBuf::from("/cache/other");
        cache.insert(
            other.clone(),
            "alpha".into(),
            4,
            vec![file_item("other", "other", false, 1)],
            now,
        );
        assert_eq!(
            cache.get(&other, "alpha", 4, now).unwrap()[0].title,
            "other"
        );

        let mut cache = FileSearchCache::default();
        let fresh = now + SEARCH_CACHE_TTL;
        cache.insert(root.clone(), "stale".into(), 1, Vec::new(), now);
        for index in 0..SEARCH_CACHE_CAPACITY {
            cache.insert(root.clone(), format!("q{index}"), 1, Vec::new(), fresh);
        }
        assert!(cache.get(&root, "stale", 1, fresh).is_none());
        assert!(cache.get(&root, "q0", 1, fresh).is_some());
        cache.insert(
            root.clone(),
            "q0".into(),
            1,
            vec![file_item("refreshed", "refreshed", false, 1)],
            fresh,
        );
        cache.insert(root.clone(), "overflow".into(), 1, Vec::new(), fresh);
        assert_eq!(
            cache.get(&root, "q0", 1, fresh).unwrap()[0].title,
            "refreshed"
        );
        assert!(cache.get(&root, "q1", 1, fresh).is_none());
        assert!(cache.get(&root, "overflow", 1, fresh).is_some());
        assert_eq!(cache.entries.len(), SEARCH_CACHE_CAPACITY);
    }

    #[tokio::test]
    #[allow(clippy::await_holding_lock)]
    async fn filename_search_cache_hits_until_ttl_and_ignores_cancelled_results() {
        let _guard = cache_test_lock();
        clear_search_cache();
        let root = tempfile::tempdir().unwrap();
        for name in ["alpha-one.txt", "alpha-two.txt", "alpha-three.txt"] {
            std::fs::write(root.path().join(name), b"x").unwrap();
        }

        let first =
            search_file_names(root.path(), "Alpha", 10, CancellationToken::new(), false).await;
        assert_eq!(first.len(), 3);

        std::fs::remove_file(root.path().join("alpha-three.txt")).unwrap();
        let cached =
            search_file_names(root.path(), "alpha", 10, CancellationToken::new(), false).await;
        assert_eq!(cached.len(), 3, "normalized repeat must hit the cache");

        let narrow =
            search_file_names(root.path(), "alpha", 1, CancellationToken::new(), false).await;
        assert_eq!(narrow.len(), 1, "limit is part of the cache key");

        backdate_search_cache();
        let refreshed =
            search_file_names(root.path(), "alpha", 10, CancellationToken::new(), false).await;
        assert_eq!(refreshed.len(), 2, "expired entries must scan again");

        clear_search_cache();
        let primed =
            search_file_names(root.path(), "alpha", 10, CancellationToken::new(), false).await;
        assert_eq!(primed.len(), 2);
        let token = CancellationToken::new();
        token.cancel();
        let cancelled = search_file_names(root.path(), "alpha", 10, token, false).await;
        assert!(cancelled.is_empty());
        std::fs::write(root.path().join("alpha-four.txt"), b"x").unwrap();
        let still_cached =
            search_file_names(root.path(), "alpha", 10, CancellationToken::new(), false).await;
        assert_eq!(
            still_cached.len(),
            2,
            "a cancelled request must not replace the cache"
        );

        clear_search_cache();
        let _cancel_walk = CancelWalkGuard::after(1);
        let partial =
            search_file_names(root.path(), "alpha", 10, CancellationToken::new(), false).await;
        drop(_cancel_walk);
        assert!(partial.len() < 3);
        let complete =
            search_file_names(root.path(), "alpha", 10, CancellationToken::new(), false).await;
        assert_eq!(
            complete.len(),
            3,
            "a cancelled walk must not cache a partial result"
        );
    }

    fn cache_test_lock() -> std::sync::MutexGuard<'static, ()> {
        static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
        LOCK.lock().unwrap_or_else(|err| err.into_inner())
    }

    fn backdate_search_cache() {
        let mut cache = lock_file_search_cache();
        for entry in &mut cache.entries {
            entry.stored_at = entry
                .stored_at
                .checked_sub(SEARCH_CACHE_TTL)
                .unwrap_or_else(|| Instant::now() - (SEARCH_CACHE_TTL + Duration::from_secs(1)));
        }
    }

    struct CancelWalkGuard;

    impl CancelWalkGuard {
        fn after(visits: usize) -> Self {
            CANCEL_WALK_AFTER_VISITS.store(visits, std::sync::atomic::Ordering::Relaxed);
            Self
        }
    }

    impl Drop for CancelWalkGuard {
        fn drop(&mut self) {
            CANCEL_WALK_AFTER_VISITS.store(usize::MAX, std::sync::atomic::Ordering::Relaxed);
        }
    }

    #[test]
    fn browse_ranks_pinyin_bands_and_keeps_empty_prefix_behavior() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path();
        std::fs::write(dir.join("xm.txt"), b"x").unwrap();
        std::fs::write(dir.join("notes.txt"), b"n").unwrap();
        std::fs::write(dir.join("项目计划.md"), b"p").unwrap();
        std::fs::write(dir.join("备份项目.md"), b"b").unwrap();
        std::fs::create_dir(dir.join("项目报告")).unwrap();
        std::fs::write(dir.join("计划草案.md"), b"j").unwrap();

        let (_, items) = browse_path(&format!("{}/xm", dir.display()), 10);
        let titles: Vec<_> = items.iter().map(|item| item.title.as_str()).collect();
        assert_eq!(titles, vec!["xm.txt", "项目报告", "项目计划.md"]);
        let exact = items.iter().find(|item| item.title == "xm.txt").unwrap();
        let folder = items.iter().find(|item| item.title == "项目报告").unwrap();
        assert!(exact.score >= MatchClass::ExactPrefix.base() - 10);
        assert!(folder.score < MatchClass::FullPinyin.base());
        assert!(folder.score >= MatchClass::Initials.base() - 10);
        assert!(exact.score - folder.score > 1_200);
        assert!(items.windows(2).all(|pair| pair[0].score > pair[1].score));

        let (_, spelled) = browse_path(&format!("{}/xiangmu", dir.display()), 10);
        let spelled: Vec<_> = spelled.iter().map(|item| item.title.as_str()).collect();
        assert_eq!(spelled, vec!["项目报告", "项目计划.md"]);

        let (_, han) = browse_path(&format!("{}/计划", dir.display()), 10);
        assert_eq!(han[0].title, "计划草案.md");
        assert_eq!(han[1].title, "项目计划.md");
        assert!(han[0].score >= MatchClass::ExactPrefix.base() - 10);
        assert!(
            han[1].score < MatchClass::ExactPrefix.base() - 1_000,
            "a han substring stays below an exact prefix"
        );

        let listing = format!("{}/", dir.display());
        let (_, all) = browse_path(&listing, 10);
        assert_eq!(all[0].kind, ItemKind::Directory);
        assert!(all.windows(2).all(|pair| pair[0].score > pair[1].score));
    }

    #[test]
    fn walk_matches_pinyin_and_keeps_literal_and_skip_rules() {
        let _guard = cache_test_lock();
        let root = tempfile::tempdir().unwrap();
        std::fs::write(root.path().join("项目.pdf"), b"a").unwrap();
        std::fs::write(root.path().join("2024项目.pdf"), b"b").unwrap();
        std::fs::write(root.path().join("备份项目.md"), b"c").unwrap();
        std::fs::write(root.path().join("备份-项目.md"), b"d").unwrap();
        std::fs::write(root.path().join("about.txt"), b"e").unwrap();
        std::fs::write(root.path().join("notes.txt"), b"n").unwrap();
        std::fs::create_dir_all(root.path().join("node_modules").join("pkg")).unwrap();
        std::fs::write(
            root.path().join("node_modules").join("pkg").join("项目.js"),
            b"z",
        )
        .unwrap();

        let token = CancellationToken::new();
        let initials = walk_blocking(root.path(), "xm", 10, &token);
        let titles: Vec<_> = initials.iter().map(|item| item.title.as_str()).collect();
        assert!(titles.contains(&"项目.pdf"));
        assert!(titles.contains(&"2024项目.pdf"));
        assert!(!titles.contains(&"备份项目.md"));
        assert!(!titles.contains(&"备份-项目.md"));
        assert!(!titles.contains(&"about.txt"));
        assert!(titles.iter().all(|title| !title.ends_with(".js")));

        let spelled = walk_blocking(root.path(), "xiangmu", 10, &token);
        let titles: Vec<_> = spelled.iter().map(|item| item.title.as_str()).collect();
        assert!(titles.contains(&"项目.pdf"));
        assert!(titles.contains(&"2024项目.pdf"));
        assert!(titles.contains(&"备份-项目.md"));
        assert!(!titles.contains(&"备份项目.md"));

        let notes = walk_blocking(root.path(), "notes", 10, &token);
        assert_eq!(notes.len(), 1);
        assert!(notes[0].path.as_deref().unwrap().ends_with("notes.txt"));

        token.cancel();
        assert!(walk_blocking(root.path(), "xiangmu", 10, &token).is_empty());
    }

    #[test]
    fn pinyin_index_hot_scan_anchors_common_folders_and_full_scan_goes_wider() {
        let root = tempfile::tempdir().unwrap();
        std::fs::create_dir(root.path().join("Desktop")).unwrap();
        std::fs::write(root.path().join("Desktop").join("项目计划.md"), b"a").unwrap();
        std::fs::create_dir_all(
            root.path()
                .join("Documents")
                .join("node_modules")
                .join("pkg"),
        )
        .unwrap();
        std::fs::write(root.path().join("Documents").join("备份项目.md"), b"b").unwrap();
        std::fs::write(
            root.path()
                .join("Documents")
                .join("node_modules")
                .join("pkg")
                .join("项目.js"),
            b"z",
        )
        .unwrap();
        std::fs::create_dir(root.path().join("Downloads")).unwrap();
        std::fs::write(root.path().join("Downloads").join("2024项目.pdf"), b"c").unwrap();
        std::fs::write(root.path().join("别处项目.txt"), b"d").unwrap();
        std::fs::create_dir_all(root.path().join("other").join("sub").join("nested")).unwrap();
        std::fs::write(
            root.path().join("other").join("sub").join("浅层项目.md"),
            b"s",
        )
        .unwrap();
        std::fs::write(
            root.path()
                .join("other")
                .join("sub")
                .join("nested")
                .join("深层项目.md"),
            b"n",
        )
        .unwrap();
        std::fs::create_dir_all(root.path().join("Library").join("项目")).unwrap();
        std::fs::write(
            root.path().join("Library").join("项目").join("隐藏.md"),
            b"h",
        )
        .unwrap();

        let token = CancellationToken::new();
        let hits = pinyin_index_hits(root.path(), "xm", 10, &token);
        let titles: Vec<_> = hits.iter().map(|item| item.title.as_str()).collect();
        assert!(titles.contains(&"项目计划.md"), "{titles:?}");
        assert!(titles.contains(&"2024项目.pdf"), "{titles:?}");
        assert!(!titles.contains(&"备份项目.md"), "{titles:?}");
        assert!(!titles.contains(&"别处项目.txt"), "{titles:?}");
        assert!(titles.iter().all(|title| *title != "项目.js"));

        let full = build_snapshot(root.path(), ScanKind::Full, &token).unwrap();
        let names: Vec<_> = full
            .entries
            .iter()
            .map(|entry| entry.name.as_str())
            .collect();
        assert!(names.contains(&"别处项目.txt"));
        assert!(names.contains(&"项目计划.md"));
        assert!(names.contains(&"浅层项目.md"));
        assert!(!names.contains(&"深层项目.md"));
        assert!(!names.contains(&"隐藏.md"));
        assert!(!names.contains(&"项目.js"));
        assert_eq!(PINYIN_INDEX_TTL, Duration::from_secs(60));
    }

    #[test]
    fn merged_results_keep_exact_prefix_ahead_of_pinyin_and_drop_weak_duplicates() {
        let exact = file_item(
            "xml.txt",
            "/tmp/xml.txt",
            false,
            MatchClass::ExactPrefix.base(),
        );
        let weak = file_item(
            "example.txt",
            "/tmp/example.txt",
            false,
            MatchClass::LiteralSubstring.base(),
        );
        let pinyin = file_item(
            "项目.pdf",
            "/tmp/项目.pdf",
            false,
            MatchClass::Initials.base(),
        );
        let merged = merge_search_items(vec![weak, exact], vec![pinyin], 2);
        assert_eq!(
            merged
                .iter()
                .map(|item| item.title.as_str())
                .collect::<Vec<_>>(),
            vec!["xml.txt", "项目.pdf"]
        );

        let low = file_item(
            "项目.pdf",
            "/tmp/项目.pdf",
            false,
            MatchClass::LiteralSubstring.base(),
        );
        let high = file_item(
            "项目.pdf",
            "/tmp/项目.pdf",
            false,
            MatchClass::FullPinyin.base(),
        );
        let deduped = merge_search_items(vec![low], vec![high], 5);
        assert_eq!(deduped.len(), 1);
        assert_eq!(deduped[0].score, MatchClass::FullPinyin.base());
    }

    #[tokio::test]
    #[allow(clippy::await_holding_lock)]
    async fn pinyin_results_are_cached_only_after_a_completed_search() {
        let _guard = cache_test_lock();
        clear_search_cache();
        let root = tempfile::tempdir().unwrap();
        std::fs::write(root.path().join("项目计划.md"), b"x").unwrap();

        let found = search_file_names(root.path(), "xm", 10, CancellationToken::new(), false).await;
        assert!(found.iter().any(|item| item.title == "项目计划.md"));

        std::fs::remove_file(root.path().join("项目计划.md")).unwrap();
        let cached =
            search_file_names(root.path(), "XM", 10, CancellationToken::new(), false).await;
        assert!(
            cached.iter().any(|item| item.title == "项目计划.md"),
            "pinyin hits must be stored in the filename cache"
        );

        clear_search_cache();
        let gone = search_file_names(root.path(), "xm", 10, CancellationToken::new(), false).await;
        assert!(gone.iter().all(|item| item.title != "项目计划.md"));

        std::fs::write(root.path().join("项目计划.md"), b"x").unwrap();
        let token = CancellationToken::new();
        token.cancel();
        let cancelled = search_file_names(root.path(), "xm", 10, token, false).await;
        assert!(cancelled.is_empty());
        std::fs::remove_file(root.path().join("项目计划.md")).unwrap();
        let not_cached =
            search_file_names(root.path(), "xm", 10, CancellationToken::new(), false).await;
        assert!(
            not_cached.is_empty(),
            "a cancelled pinyin query must not fill the cache"
        );
        clear_search_cache();
    }

    #[test]
    fn path_actions_fill_five_compact_slots_without_host_vscode() {
        let home = dirs::home_dir().unwrap();
        let home = home.to_string_lossy();
        let file = format!("{home}/docs/notes.txt");
        let directory = format!("{home}/docs");
        let vscode = "/Applications/Visual Studio Code.app";

        let with_editor = path_actions_with_editors(&file, false, Some(vscode));
        assert_eq!(
            action_ids(&with_editor),
            [
                "reveal-in-finder",
                "open-in-vscode",
                "copy-path",
                "copy-absolute-path",
                "copy-name",
            ]
        );
        assert!(matches!(
            &with_editor[1].action,
            ItemAction::OpenWithApp { path, app } if path == &file && app == vscode
        ));
        assert_eq!(with_editor[1].icon_key.as_deref(), Some("vscode"));
        assert!(matches!(
            &with_editor[2].action,
            ItemAction::CopyText { text } if text == "~/docs/notes.txt"
        ));
        assert!(matches!(
            &with_editor[3].action,
            ItemAction::CopyPath { path } if path == &file
        ));
        assert_eq!(with_editor[3].icon_key.as_deref(), Some("copy-absolute"));
        assert!(matches!(
            &with_editor[4].action,
            ItemAction::CopyText { text } if text == "notes.txt"
        ));
        assert_eq!(with_editor.len(), 5);

        let directory_with_editor = path_actions_with_editors(&directory, true, Some(vscode));
        assert_eq!(directory_with_editor.len(), 5);
        assert!(!action_ids(&directory_with_editor).contains(&"open-in-terminal"));

        let directory_without_editor = path_actions_with_editors(&directory, true, None);
        assert_eq!(
            action_ids(&directory_without_editor),
            [
                "reveal-in-finder",
                "open-in-terminal",
                "copy-path",
                "copy-absolute-path",
                "copy-name",
            ]
        );
        assert!(matches!(
            &directory_without_editor[1].action,
            ItemAction::OpenWithApp { path, app }
                if path == &directory && app == terminal_app()
        ));

        let absolute_dir = "/tmp/spark-notes";
        let absolute_with_editor = path_actions_with_editors(absolute_dir, true, Some(vscode));
        assert_eq!(
            action_ids(&absolute_with_editor),
            [
                "reveal-in-finder",
                "open-in-vscode",
                "copy-path",
                "copy-name",
                "open-in-terminal",
            ]
        );
        assert!(matches!(
            &absolute_with_editor[2].action,
            ItemAction::CopyPath { path } if path == absolute_dir
        ));
        let absolute_without_editor = path_actions_with_editors(absolute_dir, true, None);
        assert_eq!(
            action_ids(&absolute_without_editor),
            [
                "reveal-in-finder",
                "open-in-terminal",
                "copy-path",
                "copy-name",
            ]
        );
        let absolute_file = path_actions_with_editors("/tmp/notes.txt", false, None);
        assert_eq!(
            action_ids(&absolute_file),
            ["reveal-in-finder", "copy-path", "copy-name"]
        );
        assert!(
            absolute_file
                .iter()
                .all(|action| action.id != "open-in-terminal")
        );

        let bundle = path_actions("/tmp/Example.app");
        assert_eq!(action_ids(&bundle), ["reveal-in-finder", "copy-path"]);
        assert!(bundle.iter().all(|action| action.id != "open-in-vscode"));
        assert!(matches!(
            &bundle[1].action,
            ItemAction::CopyPath { path } if path == "/tmp/Example.app"
        ));
    }
}
