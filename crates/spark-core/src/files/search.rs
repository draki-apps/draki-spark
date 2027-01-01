#![allow(unused_imports)]
#[allow(unused_imports)]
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

#[allow(unused_imports)]
use super::*;

pub(super) fn effective_home_dir() -> Option<PathBuf> {
    crate::bdd_fixture::active()
        .and_then(|fixture| fixture.home_dir())
        .or_else(dirs::home_dir)
}

/// True when `raw` starts with an ASCII Windows drive prefix like `C:/` or `C:\`.
pub fn is_windows_drive_path(raw: &str) -> bool {
    let bytes = raw.as_bytes();
    bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && matches!(bytes[2], b'/' | b'\\')
}

pub(super) fn is_windows_drive_root(raw: &str) -> bool {
    is_windows_drive_path(raw) && raw[2..].bytes().all(|byte| matches!(byte, b'/' | b'\\'))
}

/// Replaces a home-directory prefix with `~`.
pub fn shorten_home_path(path: &str) -> String {
    let Some(home) = effective_home_dir() else {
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

/// True when the trimmed query starts a filesystem browse (`/`, `~`, or `C:/`).
pub fn is_path_browse_query(raw: &str) -> bool {
    let trimmed = raw.trim();
    trimmed.starts_with('/') || trimmed.starts_with('~') || is_windows_drive_path(trimmed)
}

/// Lists one directory level for a `/`, `~`, or drive-letter query.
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
        if is_windows_drive_root(trimmed) {
            return format!("{}:/", trimmed.as_bytes()[0] as char);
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
    if let Some(fixture_home) = crate::bdd_fixture::active().and_then(|fixture| fixture.home_dir())
    {
        return search_file_names(&fixture_home, query, limit, cancel, false).await;
    }
    let Some(home) = dirs::home_dir() else {
        return Vec::new();
    };
    search_file_names(&home, query, limit, cancel, true).await
}

/// Drops cached filename-search results so later queries read the filesystem again.
pub fn clear_search_cache() {
    lock_file_search_cache().entries.clear();
}

pub(super) async fn search_file_names(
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

pub(super) async fn search_with_spotlight(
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

pub(super) fn merge_search_items(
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

pub(super) async fn walk_files(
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

pub(super) fn cached_file_names(root: &Path, query: &str, limit: usize) -> Option<Vec<SearchItem>> {
    lock_file_search_cache().get(root, query, limit, Instant::now())
}

pub(super) fn store_file_names(root: &Path, query: &str, limit: usize, items: &[SearchItem]) {
    lock_file_search_cache().insert(
        root.to_path_buf(),
        query.to_string(),
        limit,
        items.to_vec(),
        Instant::now(),
    );
}

pub(super) fn lock_file_search_cache() -> std::sync::MutexGuard<'static, FileSearchCache> {
    file_search_cache()
        .lock()
        .unwrap_or_else(|err| err.into_inner())
}

pub(super) fn file_search_cache() -> &'static Mutex<FileSearchCache> {
    static CACHE: OnceLock<Mutex<FileSearchCache>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(FileSearchCache::default()))
}

#[derive(Default)]
pub(super) struct FileSearchCache {
    pub(super) entries: VecDeque<CachedFileSearch>,
}

pub(super) struct CachedFileSearch {
    pub(super) root: PathBuf,
    pub(super) query: String,
    pub(super) limit: usize,
    pub(super) items: Vec<SearchItem>,
    pub(super) stored_at: Instant,
}

impl CachedFileSearch {
    pub(super) fn matches(&self, root: &Path, query: &str, limit: usize) -> bool {
        self.limit == limit && self.query == query && self.root == root
    }

    pub(super) fn fresh(&self, now: Instant) -> bool {
        now.saturating_duration_since(self.stored_at) < SEARCH_CACHE_TTL
    }
}

impl FileSearchCache {
    pub(super) fn get(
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

    pub(super) fn insert(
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

    pub(super) fn purge_expired(&mut self, now: Instant) {
        self.entries.retain(|entry| entry.fresh(now));
    }

    pub(super) fn position(&self, root: &Path, query: &str, limit: usize) -> Option<usize> {
        self.entries
            .iter()
            .position(|entry| entry.matches(root, query, limit))
    }
}
