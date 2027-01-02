use std::collections::HashSet;
use std::path::{Path, PathBuf};

use tokio_util::sync::CancellationToken;

use crate::model::{SearchItem, TriggerBadge};

use super::{
    browse_target, cached_file_names, files_badge, is_pinyin_index_query, list_directory,
    lock_file_search_cache, lock_pinyin_index, mdfind_search, normalize_cache_query,
    pinyin_index_hits, store_file_names, walk_blocking,
};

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

/// True when `raw` starts with a Windows UNC prefix like `\\server\share` or `\\?\C:\dir`.
pub fn is_windows_unc_path(raw: &str) -> bool {
    let bytes = raw.as_bytes();
    bytes.len() >= 3 && bytes[0] == b'\\' && bytes[1] == b'\\' && bytes[2] != b'\\'
}

pub(super) fn is_windows_drive_root(raw: &str) -> bool {
    is_windows_drive_path(raw)
        && raw
            .get(2..)
            .is_some_and(|tail| tail.bytes().all(|byte| matches!(byte, b'/' | b'\\')))
}

/// Replaces a home-directory prefix with `~`.
pub fn shorten_home_path(path: &str) -> String {
    let Some(home) = effective_home_dir() else {
        return path.to_string();
    };
    shorten_with_home(path, &home)
}

pub(super) fn shorten_with_home(path: &str, home: &Path) -> String {
    let input = Path::new(path);
    if input == home {
        return "~".to_string();
    }
    if let Ok(rest) = input.strip_prefix(home) {
        let rel = rest.to_string_lossy().replace('\\', "/");
        let rel = rel.trim_matches('/');
        return if rel.is_empty() {
            "~".to_string()
        } else {
            format!("~/{rel}")
        };
    }
    // Cross-OS Windows drive/UNC home prefix matching when slash styles or drive letter cases differ.
    let home_str = home.to_string_lossy();
    if (is_windows_drive_path(path) && is_windows_drive_path(&home_str))
        || (is_windows_unc_path(path) && is_windows_unc_path(&home_str))
    {
        let norm_path = normalize_windows_key(path);
        let norm_home = normalize_windows_key(&home_str);
        if norm_path == norm_home {
            return "~".to_string();
        }
        let home_prefix = if norm_home.ends_with('/') {
            norm_home
        } else {
            format!("{norm_home}/")
        };
        if let Some(rel) = norm_path.strip_prefix(&home_prefix) {
            let rel = rel.trim_matches('/');
            return if rel.is_empty() {
                "~".to_string()
            } else {
                format!("~/{rel}")
            };
        }
    }
    path.to_string()
}

/// True when the trimmed query starts a filesystem browse (`/`, `~`, `C:/`, or `\\server\share`).
pub fn is_path_browse_query(raw: &str) -> bool {
    let trimmed = raw.trim();
    trimmed.starts_with('/')
        || trimmed.starts_with('~')
        || is_windows_drive_path(trimmed)
        || is_windows_unc_path(trimmed)
}

/// Lists one directory level for a `/`, `~`, drive-letter, or UNC query.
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

pub(super) fn normalize_windows_key(raw: &str) -> String {
    let trimmed = raw.trim();
    if is_windows_drive_root(trimmed) {
        let drive = (trimmed.as_bytes()[0]).to_ascii_uppercase() as char;
        return format!("{drive}:/");
    }
    if is_windows_drive_path(trimmed) {
        let drive = (trimmed.as_bytes()[0]).to_ascii_uppercase() as char;
        let tail = trimmed
            .get(2..)
            .unwrap_or("")
            .replace('\\', "/")
            .trim_end_matches('/')
            .to_owned();
        return if tail.is_empty() {
            format!("{drive}:/")
        } else {
            format!("{drive}:{tail}")
        };
    }
    if is_windows_unc_path(trimmed) {
        let body = trimmed
            .trim_start_matches('\\')
            .replace('\\', "/")
            .trim_end_matches('/')
            .to_owned();
        return format!("//{body}");
    }
    trimmed.trim_end_matches(['/', '\\']).to_string()
}

/// True when two filesystem paths name the same entry, ignoring a trailing separator.
pub fn equivalent_paths(left: &str, right: &str) -> bool {
    fn key(raw: &str) -> String {
        let trimmed = raw.trim();
        if trimmed == "/" {
            return "/".to_string();
        }
        if is_windows_drive_path(trimmed) || is_windows_unc_path(trimmed) {
            return normalize_windows_key(trimmed);
        }
        trimmed.trim_end_matches(['/', '\\']).to_string()
    }
    let left_key = key(left);
    let right_key = key(right);
    if left_key == right_key {
        return true;
    }
    match (
        std::fs::canonicalize(left.trim()),
        std::fs::canonicalize(right.trim()),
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
    lock_file_search_cache().clear();
    lock_pinyin_index().snapshot = None;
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
    let normalized = normalize_cache_query(trimmed);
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
    let mut seen = HashSet::with_capacity(literal.len());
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
