//! Poison-tolerant, memory-bounded LRU cache for regular-file [`FilePreview`] results.
//!
//! Keeps repeated arrow-key navigation over search results instantaneous without
//! re-reading files, re-parsing ZIP central directories, or re-probing headers.

use std::collections::{HashMap, VecDeque};
use std::fs::Metadata;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::UNIX_EPOCH;

use crate::model::FilePreview;
use crate::provider::PreviewPlatform;

pub(crate) const MAX_PREVIEW_LRU_ENTRIES: usize = 128;
pub(crate) const MAX_PREVIEW_LRU_BYTES: usize = 4 * 1024 * 1024;
const MAX_SINGLE_ENTRY_BYTES: usize = MAX_PREVIEW_LRU_BYTES / 4;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct PreviewCacheKey {
    pub(crate) resolved_path: PathBuf,
    pub(crate) display_path: String,
    pub(crate) file_len: u64,
    pub(crate) mtime_secs: u64,
    pub(crate) mtime_nanos: u32,
    pub(crate) file_id: u64,
    pub(crate) ctime_nanos: i128,
    pub(crate) page: u32,
    pub(crate) platform: PreviewPlatform,
    pub(crate) config_hash: u64,
}

impl PreviewCacheKey {
    pub(crate) fn from_metadata(
        display_path: String,
        resolved_path: PathBuf,
        meta: &Metadata,
        page: u32,
        platform: PreviewPlatform,
        config_hash: u64,
    ) -> Self {
        let modified = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok());
        let mtime_secs = modified.map(|d| d.as_secs()).unwrap_or(0);
        let mtime_nanos = modified.map(|d| d.subsec_nanos()).unwrap_or(0);
        #[cfg(unix)]
        let (file_id, ctime_nanos) = {
            use std::os::unix::fs::MetadataExt;
            let ctime = i128::from(meta.ctime())
                .saturating_mul(1_000_000_000)
                .saturating_add(i128::from(meta.ctime_nsec()));
            (meta.ino(), ctime)
        };
        #[cfg(not(unix))]
        let (file_id, ctime_nanos) = (0u64, 0i128);

        Self {
            resolved_path,
            display_path,
            file_len: meta.len(),
            mtime_secs,
            mtime_nanos,
            file_id,
            ctime_nanos,
            page,
            platform,
            config_hash,
        }
    }
}

struct CachedItem {
    preview: FilePreview,
    approx_bytes: usize,
    stamp: u64,
}

pub(crate) struct PreviewLruCache {
    max_entries: usize,
    max_bytes: usize,
    total_bytes: usize,
    next_stamp: u64,
    entries: HashMap<PreviewCacheKey, CachedItem>,
    order: VecDeque<(PreviewCacheKey, u64)>,
}

impl PreviewLruCache {
    pub(crate) fn new(max_entries: usize, max_bytes: usize) -> Self {
        Self {
            max_entries: max_entries.max(1),
            max_bytes: max_bytes.max(1024),
            total_bytes: 0,
            next_stamp: 1,
            entries: HashMap::new(),
            order: VecDeque::new(),
        }
    }

    pub(crate) fn get(&mut self, key: &PreviewCacheKey) -> Option<FilePreview> {
        let valid_disk_artifact = {
            let item = self.entries.get(key)?;
            item.preview.image_path.is_empty() || Path::new(&item.preview.image_path).is_file()
        };
        if !valid_disk_artifact {
            if let Some(removed) = self.entries.remove(key) {
                self.total_bytes = self.total_bytes.saturating_sub(removed.approx_bytes);
            }
            return None;
        }
        let stamp = self.alloc_stamp();
        let item = self.entries.get_mut(key)?;
        item.stamp = stamp;
        let cloned = item.preview.clone();
        self.order.push_back((key.clone(), stamp));
        self.compact_order_if_needed();
        Some(cloned)
    }

    pub(crate) fn insert(&mut self, key: PreviewCacheKey, preview: FilePreview) {
        if matches!(preview.kind.as_str(), "directory" | "error") {
            return;
        }
        let approx_bytes = estimate_preview_bytes(&preview);
        let single_cap = (self.max_bytes / 2).clamp(512, MAX_SINGLE_ENTRY_BYTES);
        if approx_bytes > single_cap || approx_bytes > self.max_bytes {
            return;
        }
        if let Some(old) = self.entries.remove(&key) {
            self.total_bytes = self.total_bytes.saturating_sub(old.approx_bytes);
        }
        while self.entries.len() >= self.max_entries
            || self.total_bytes.saturating_add(approx_bytes) > self.max_bytes
        {
            if !self.evict_oldest() {
                break;
            }
        }
        if self.entries.len() >= self.max_entries
            || self.total_bytes.saturating_add(approx_bytes) > self.max_bytes
        {
            return;
        }
        let stamp = self.alloc_stamp();
        self.total_bytes = self.total_bytes.saturating_add(approx_bytes);
        self.order.push_back((key.clone(), stamp));
        self.entries.insert(
            key,
            CachedItem {
                preview,
                approx_bytes,
                stamp,
            },
        );
        self.compact_order_if_needed();
    }

    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.entries.len()
    }

    #[cfg(test)]
    pub(crate) fn total_bytes(&self) -> usize {
        self.total_bytes
    }

    fn alloc_stamp(&mut self) -> u64 {
        let s = self.next_stamp;
        self.next_stamp = self.next_stamp.wrapping_add(1);
        s
    }

    fn evict_oldest(&mut self) -> bool {
        while let Some((oldest_key, queued_stamp)) = self.order.pop_front() {
            let should_remove = self
                .entries
                .get(&oldest_key)
                .is_some_and(|item| item.stamp == queued_stamp);
            if should_remove && let Some(removed) = self.entries.remove(&oldest_key) {
                self.total_bytes = self.total_bytes.saturating_sub(removed.approx_bytes);
                return true;
            }
        }
        false
    }

    fn compact_order_if_needed(&mut self) {
        let threshold = self.max_entries.saturating_mul(4).max(32);
        if self.order.len() <= threshold {
            return;
        }
        let mut pairs: Vec<(PreviewCacheKey, u64)> = self
            .entries
            .iter()
            .map(|(k, v)| (k.clone(), v.stamp))
            .collect();
        pairs.sort_by_key(|pair| pair.1);
        self.order = pairs.into_iter().collect();
    }
}

pub(crate) fn estimate_preview_bytes(preview: &FilePreview) -> usize {
    let base = std::mem::size_of::<FilePreview>()
        .saturating_add(preview.path.len())
        .saturating_add(preview.name.len())
        .saturating_add(preview.kind.len())
        .saturating_add(preview.language.len())
        .saturating_add(preview.summary.len())
        .saturating_add(preview.markdown.len())
        .saturating_add(preview.image_path.len());
    let entries_bytes: usize = preview
        .entries
        .iter()
        .map(|entry| {
            std::mem::size_of::<crate::model::PreviewDirEntry>()
                .saturating_add(entry.name.len())
                .saturating_add(entry.path.len())
                .saturating_add(entry.meta.len())
        })
        .sum();
    base.saturating_add(entries_bytes)
}

pub(crate) fn global_preview_lru() -> &'static Mutex<PreviewLruCache> {
    static CACHE: OnceLock<Mutex<PreviewLruCache>> = OnceLock::new();
    CACHE.get_or_init(|| {
        Mutex::new(PreviewLruCache::new(
            MAX_PREVIEW_LRU_ENTRIES,
            MAX_PREVIEW_LRU_BYTES,
        ))
    })
}

pub(crate) fn lookup_cached_preview(key: &PreviewCacheKey) -> Option<FilePreview> {
    let mut guard = global_preview_lru()
        .lock()
        .unwrap_or_else(|err| err.into_inner());
    guard.get(key)
}

pub(crate) fn store_cached_preview(key: PreviewCacheKey, preview: &FilePreview) {
    if matches!(preview.kind.as_str(), "directory" | "error") {
        return;
    }
    let mut guard = global_preview_lru()
        .lock()
        .unwrap_or_else(|err| err.into_inner());
    guard.insert(key, preview.clone());
}
