use std::borrow::Cow;
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::model::SearchItem;

pub(super) const WARM_FILE_CACHE_TTL: Duration = Duration::from_secs(25);
pub(super) const WARM_FILE_CACHE_CAPACITY: usize = 64;
pub(super) const WARM_FILE_CACHE_MAX_BYTES: usize = 2 * 1024 * 1024;
pub(super) const MAX_WARM_QUERY_BYTES: usize = 1024;

#[derive(Default)]
pub(super) struct WarmFileCache {
    pub(super) entries: VecDeque<WarmFileEntry>,
    pub(super) total_bytes: usize,
}

pub(super) struct WarmFileEntry {
    pub(super) root: PathBuf,
    pub(super) query: String,
    pub(super) limit: usize,
    pub(super) items: Arc<[SearchItem]>,
    pub(super) approx_bytes: usize,
    pub(super) stored_at: Instant,
}

impl WarmFileEntry {
    #[inline]
    fn fresh(&self, now: Instant) -> bool {
        now.saturating_duration_since(self.stored_at) < WARM_FILE_CACHE_TTL
    }
}

impl WarmFileCache {
    fn evict_expired(&mut self, now: Instant) {
        let mut idx = 0;
        while idx < self.entries.len() {
            if self.entries[idx].fresh(now) {
                idx += 1;
            } else if let Some(removed) = self.entries.remove(idx) {
                self.total_bytes = self.total_bytes.saturating_sub(removed.approx_bytes);
            }
        }
    }

    fn find_and_promote(
        &mut self,
        root: &Path,
        query: &str,
        limit: usize,
        now: Instant,
    ) -> Option<&WarmFileEntry> {
        self.evict_expired(now);
        let pos = self
            .entries
            .iter()
            .rposition(|e| e.root == root && e.query == query && e.limit >= limit)?;
        if pos + 1 < self.entries.len()
            && let Some(promoted) = self.entries.remove(pos)
        {
            self.entries.push_back(promoted);
        }
        self.entries.back()
    }

    pub(super) fn contains_fresh(
        &mut self,
        root: &Path,
        query: &str,
        limit: usize,
        now: Instant,
    ) -> bool {
        self.find_and_promote(root, query, limit, now).is_some()
    }

    pub(super) fn get(
        &mut self,
        root: &Path,
        query: &str,
        limit: usize,
        now: Instant,
    ) -> Option<Vec<SearchItem>> {
        let hit = self.find_and_promote(root, query, limit, now)?;
        Some(hit.items.iter().take(limit).cloned().collect())
    }

    pub(super) fn insert(
        &mut self,
        root: PathBuf,
        query: String,
        limit: usize,
        items: Arc<[SearchItem]>,
        now: Instant,
    ) {
        if query.is_empty() || query.len() > MAX_WARM_QUERY_BYTES || limit == 0 {
            return;
        }
        let approx_bytes = estimate_entry_bytes(&root, &query, &items);
        if approx_bytes > WARM_FILE_CACHE_MAX_BYTES {
            return;
        }

        let mut idx = 0;
        while idx < self.entries.len() {
            let entry = &self.entries[idx];
            let keep = entry.fresh(now)
                && (entry.root != root || entry.query != query || entry.limit > limit);
            if keep {
                idx += 1;
            } else if let Some(removed) = self.entries.remove(idx) {
                self.total_bytes = self.total_bytes.saturating_sub(removed.approx_bytes);
            }
        }

        while self.entries.len() >= WARM_FILE_CACHE_CAPACITY
            || self.total_bytes.saturating_add(approx_bytes) > WARM_FILE_CACHE_MAX_BYTES
        {
            let Some(evicted) = self.entries.pop_front() else {
                self.total_bytes = 0;
                break;
            };
            self.total_bytes = self.total_bytes.saturating_sub(evicted.approx_bytes);
        }

        self.total_bytes = self.total_bytes.saturating_add(approx_bytes);
        self.entries.push_back(WarmFileEntry {
            root,
            query,
            limit,
            items,
            approx_bytes,
            stored_at: now,
        });
    }
}

fn estimate_entry_bytes(root: &Path, query: &str, items: &[SearchItem]) -> usize {
    let mut bytes = std::mem::size_of::<WarmFileEntry>()
        .saturating_add(root.as_os_str().len())
        .saturating_add(query.len());
    for item in items {
        bytes = bytes
            .saturating_add(std::mem::size_of::<SearchItem>())
            .saturating_add(item.id.len())
            .saturating_add(item.title.len())
            .saturating_add(item.subtitle.len())
            .saturating_add(item.icon_key.len())
            .saturating_add(item.path.as_deref().map_or(0, str::len))
            .saturating_add(item.preview_text.as_deref().map_or(0, str::len));
    }
    bytes
}

/// Normalizes a warm-file query key without allocating when `terms` is already lowercase or CJK.
#[inline]
pub(super) fn normalize_warm_query(terms: &str) -> Option<Cow<'_, str>> {
    let trimmed = terms.trim();
    if trimmed.is_empty() || trimmed.len() > MAX_WARM_QUERY_BYTES {
        return None;
    }
    if trimmed.is_ascii() {
        if trimmed.bytes().any(|b| b.is_ascii_uppercase()) {
            Some(Cow::Owned(trimmed.to_ascii_lowercase()))
        } else {
            Some(Cow::Borrowed(trimmed))
        }
    } else if trimmed.chars().any(char::is_uppercase) {
        Some(Cow::Owned(trimmed.to_lowercase()))
    } else {
        Some(Cow::Borrowed(trimmed))
    }
}

fn effective_file_root() -> Option<PathBuf> {
    crate::bdd_fixture::active()
        .and_then(|fixture| fixture.home_dir())
        .or_else(dirs::home_dir)
}

pub(super) fn store_warm_files(
    cache: &Mutex<WarmFileCache>,
    terms: &str,
    limit: usize,
    items: &[SearchItem],
) {
    if limit == 0 {
        return;
    }
    let Some(query) = normalize_warm_query(terms) else {
        return;
    };
    let Some(root) = effective_file_root() else {
        return;
    };
    let shared: Arc<[SearchItem]> = Arc::from(items);
    let mut guard = cache
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    guard.insert(root, query.into_owned(), limit, shared, Instant::now());
}

pub(super) fn has_warm_files(cache: &Mutex<WarmFileCache>, terms: &str, limit: usize) -> bool {
    if limit == 0 {
        return false;
    }
    let Some(query) = normalize_warm_query(terms) else {
        return false;
    };
    let Some(root) = effective_file_root() else {
        return false;
    };
    let mut guard = cache
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    guard.contains_fresh(&root, &query, limit, Instant::now())
}

pub(super) fn cached_warm_files(
    cache: &Mutex<WarmFileCache>,
    terms: &str,
    limit: usize,
) -> Option<Vec<SearchItem>> {
    if limit == 0 {
        return None;
    }
    let query = normalize_warm_query(terms)?;
    let root = effective_file_root()?;
    let mut guard = cache
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    guard.get(&root, &query, limit, Instant::now())
}
