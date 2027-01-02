use std::borrow::Cow;
use std::collections::VecDeque;
use std::mem::size_of;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

use crate::model::{NamedAction, SearchItem};

use super::{SEARCH_CACHE_CAPACITY, SEARCH_CACHE_MAX_BYTES, SEARCH_CACHE_TTL};

/// Borrows already-lowercase queries without heap allocation on every keystroke.
pub(super) fn normalize_cache_query(trimmed: &str) -> Cow<'_, str> {
    if trimmed.is_ascii() {
        if !trimmed.bytes().any(|byte| byte.is_ascii_uppercase()) {
            Cow::Borrowed(trimmed)
        } else {
            Cow::Owned(trimmed.to_ascii_lowercase())
        }
    } else if !trimmed.chars().any(char::is_uppercase) {
        Cow::Borrowed(trimmed)
    } else {
        Cow::Owned(trimmed.to_lowercase())
    }
}

pub(super) fn cached_file_names(root: &Path, query: &str, limit: usize) -> Option<Vec<SearchItem>> {
    lock_file_search_cache().get(root, query, limit, Instant::now())
}

pub(super) fn store_file_names(root: &Path, query: &str, limit: usize, items: &[SearchItem]) {
    lock_file_search_cache().insert(
        root.to_path_buf(),
        query.to_owned(),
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
    pub(super) total_bytes: usize,
}

pub(super) struct CachedFileSearch {
    pub(super) root: PathBuf,
    pub(super) query: String,
    pub(super) limit: usize,
    pub(super) items: Vec<SearchItem>,
    pub(super) approx_bytes: usize,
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

fn estimate_entry_bytes(root: &Path, query: &str, items: &[SearchItem]) -> usize {
    let mut total = size_of::<CachedFileSearch>()
        .saturating_add(root.as_os_str().len())
        .saturating_add(query.len());
    for item in items {
        total = total.saturating_add(estimate_item_bytes(item));
    }
    total
}

fn estimate_item_bytes(item: &SearchItem) -> usize {
    let mut bytes = size_of::<SearchItem>()
        .saturating_add(item.id.len())
        .saturating_add(item.title.len())
        .saturating_add(item.subtitle.len())
        .saturating_add(item.icon_key.len())
        .saturating_add(item.path.as_ref().map_or(0, String::len))
        .saturating_add(item.preview_text.as_ref().map_or(0, String::len))
        .saturating_add(item.badge.as_ref().map_or(0, String::len))
        .saturating_add(item.autocomplete.as_ref().map_or(0, String::len));
    for action in &item.secondary_actions {
        bytes = bytes
            .saturating_add(size_of::<NamedAction>())
            .saturating_add(action.id.len())
            .saturating_add(action.label.len())
            .saturating_add(action.shortcut_hint.len())
            .saturating_add(action.icon_key.as_ref().map_or(0, String::len));
    }
    bytes
}

impl FileSearchCache {
    pub(super) fn clear(&mut self) {
        self.entries.clear();
        self.total_bytes = 0;
    }

    pub(super) fn get(
        &mut self,
        root: &Path,
        query: &str,
        limit: usize,
        now: Instant,
    ) -> Option<Vec<SearchItem>> {
        self.purge_expired(now);
        let position = self.position(root, query, limit)?;
        let entry = self.entries.remove(position)?;
        let items = entry.items.clone();
        self.entries.push_back(entry);
        Some(items)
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
        if let Some(position) = self.position(&root, &query, limit)
            && let Some(removed) = self.entries.remove(position)
        {
            self.total_bytes = self.total_bytes.saturating_sub(removed.approx_bytes);
        }
        let approx_bytes = estimate_entry_bytes(&root, &query, &items);
        if approx_bytes > SEARCH_CACHE_MAX_BYTES {
            return;
        }
        while !self.entries.is_empty()
            && (self.entries.len() >= SEARCH_CACHE_CAPACITY
                || self.total_bytes.saturating_add(approx_bytes) > SEARCH_CACHE_MAX_BYTES)
        {
            if let Some(evicted) = self.entries.pop_front() {
                self.total_bytes = self.total_bytes.saturating_sub(evicted.approx_bytes);
            }
        }
        self.total_bytes = self.total_bytes.saturating_add(approx_bytes);
        self.entries.push_back(CachedFileSearch {
            root,
            query,
            limit,
            items,
            approx_bytes,
            stored_at: now,
        });
    }

    pub(super) fn purge_expired(&mut self, now: Instant) {
        let mut remaining_bytes = 0_usize;
        self.entries.retain(|entry| {
            let keep = entry.fresh(now);
            if keep {
                remaining_bytes = remaining_bytes.saturating_add(entry.approx_bytes);
            }
            keep
        });
        self.total_bytes = remaining_bytes;
    }

    pub(super) fn position(&self, root: &Path, query: &str, limit: usize) -> Option<usize> {
        self.entries
            .iter()
            .position(|entry| entry.matches(root, query, limit))
    }
}
