//! Private temp directory management and poison-tolerant bounded LRU result cache for OCR.

use std::collections::{HashMap, VecDeque};
use std::fs::Metadata;
use std::io;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use std::time::UNIX_EPOCH;

pub(crate) const MAX_OCR_CACHE_ENTRIES: usize = 64;
pub(crate) const MAX_OCR_CACHE_BYTES: usize = 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct OcrCacheKey {
    pub(crate) resolved_path: PathBuf,
    pub(crate) file_len: u64,
    pub(crate) mtime_secs: u64,
    pub(crate) mtime_nanos: u32,
    pub(crate) file_id: u64,
    pub(crate) ctime_nanos: i128,
}

impl OcrCacheKey {
    pub(crate) fn from_metadata(resolved_path: PathBuf, meta: &Metadata) -> Self {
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
            file_len: meta.len(),
            mtime_secs,
            mtime_nanos,
            file_id,
            ctime_nanos,
        }
    }
}

/// Ensures a private (`0700` on Unix), non-symlink per-process directory for OCR temporary PNGs.
pub(crate) fn private_ocr_temp_dir() -> io::Result<PathBuf> {
    let dir = std::env::temp_dir().join(format!("spark-ocr-{}", std::process::id()));
    if !dir.exists() {
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            let mut builder = std::fs::DirBuilder::new();
            builder.recursive(true).mode(0o700);
            builder.create(&dir)?;
        }
        #[cfg(not(unix))]
        {
            std::fs::create_dir_all(&dir)?;
        }
    }
    let meta = std::fs::symlink_metadata(&dir)?;
    if meta.file_type().is_symlink() || !meta.is_dir() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "OCR temp staging path is not a regular directory",
        ));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700));
    }
    Ok(dir)
}

struct CachedOcr {
    text: String,
    stamp: u64,
}

pub(crate) struct OcrResultCache {
    max_entries: usize,
    max_bytes: usize,
    total_bytes: usize,
    next_stamp: u64,
    entries: HashMap<OcrCacheKey, CachedOcr>,
    order: VecDeque<(OcrCacheKey, u64)>,
}

impl OcrResultCache {
    pub(crate) fn new(max_entries: usize, max_bytes: usize) -> Self {
        Self {
            max_entries: max_entries.max(1),
            max_bytes: max_bytes.max(256),
            total_bytes: 0,
            next_stamp: 1,
            entries: HashMap::new(),
            order: VecDeque::new(),
        }
    }

    pub(crate) fn get(&mut self, key: &OcrCacheKey) -> Option<String> {
        let stamp = self.next_stamp;
        let entry = self.entries.get_mut(key)?;
        self.next_stamp = self.next_stamp.wrapping_add(1);
        entry.stamp = stamp;
        let text = entry.text.clone();
        self.order.push_back((key.clone(), stamp));
        self.compact_order_if_needed();
        Some(text)
    }

    pub(crate) fn insert(&mut self, key: OcrCacheKey, text: String) {
        let cost = text.len().saturating_add(64);
        if cost > self.max_bytes / 2 {
            return;
        }
        if let Some(prev) = self.entries.remove(&key) {
            self.total_bytes = self.total_bytes.saturating_sub(prev.text.len() + 64);
        }
        while self.entries.len() >= self.max_entries
            || self.total_bytes.saturating_add(cost) > self.max_bytes
        {
            let Some((old_key, queued_stamp)) = self.order.pop_front() else {
                break;
            };
            if self
                .entries
                .get(&old_key)
                .is_some_and(|item| item.stamp == queued_stamp)
                && let Some(removed) = self.entries.remove(&old_key)
            {
                self.total_bytes = self.total_bytes.saturating_sub(removed.text.len() + 64);
            }
        }
        let stamp = self.next_stamp;
        self.next_stamp = self.next_stamp.wrapping_add(1);
        self.total_bytes = self.total_bytes.saturating_add(cost);
        self.order.push_back((key.clone(), stamp));
        self.entries.insert(key, CachedOcr { text, stamp });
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

    fn compact_order_if_needed(&mut self) {
        let threshold = self.max_entries.saturating_mul(4).max(32);
        if self.order.len() <= threshold {
            return;
        }
        let mut pairs: Vec<(OcrCacheKey, u64)> = self
            .entries
            .iter()
            .map(|(k, v)| (k.clone(), v.stamp))
            .collect();
        pairs.sort_by_key(|pair| pair.1);
        self.order = pairs.into_iter().collect();
    }
}

pub(crate) fn lookup_cached_ocr(key: &OcrCacheKey) -> Option<String> {
    static CACHE: OnceLock<Mutex<OcrResultCache>> = OnceLock::new();
    let mutex = CACHE.get_or_init(|| {
        Mutex::new(OcrResultCache::new(
            MAX_OCR_CACHE_ENTRIES,
            MAX_OCR_CACHE_BYTES,
        ))
    });
    mutex.lock().unwrap_or_else(|err| err.into_inner()).get(key)
}

pub(crate) fn store_cached_ocr(key: OcrCacheKey, text: &str) {
    static CACHE: OnceLock<Mutex<OcrResultCache>> = OnceLock::new();
    let mutex = CACHE.get_or_init(|| {
        Mutex::new(OcrResultCache::new(
            MAX_OCR_CACHE_ENTRIES,
            MAX_OCR_CACHE_BYTES,
        ))
    });
    mutex
        .lock()
        .unwrap_or_else(|err| err.into_inner())
        .insert(key, text.to_string());
}
