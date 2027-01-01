//! Two-second OS permission probe cache.
//!
//! The process-wide slot is `OnceLock<Mutex<...>>`: the `OnceLock` publishes one cache and the
//! inner `Mutex` stores the last probe plus the instant it was taken.

use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use super::OsPermissionStatus;

struct CacheEntry<T> {
    at: Instant,
    value: T,
}

pub(super) struct OsPermissionCache<T> {
    ttl: Duration,
    slot: OnceLock<Mutex<Option<CacheEntry<T>>>>,
}

impl<T: Clone> OsPermissionCache<T> {
    pub(super) fn new(ttl: Duration) -> Self {
        Self {
            ttl,
            slot: OnceLock::new(),
        }
    }

    fn entries(&self) -> &Mutex<Option<CacheEntry<T>>> {
        self.slot.get_or_init(|| Mutex::new(None))
    }

    pub(super) fn get_or_load(&self, load: impl FnOnce() -> T) -> T {
        let mut guard = self.entries().lock().expect("os permission cache poisoned");
        if let Some(entry) = guard.as_ref()
            && entry.at.elapsed() < self.ttl
        {
            return entry.value.clone();
        }
        let value = load();
        *guard = Some(CacheEntry {
            at: Instant::now(),
            value: value.clone(),
        });
        value
    }

    pub(super) fn invalidate(&self) {
        if let Some(entries) = self.slot.get() {
            *entries.lock().expect("os permission cache poisoned") = None;
        }
    }
}

pub(super) fn global_cache() -> &'static OsPermissionCache<Vec<OsPermissionStatus>> {
    static CACHE: OnceLock<OsPermissionCache<Vec<OsPermissionStatus>>> = OnceLock::new();
    CACHE.get_or_init(|| OsPermissionCache::new(Duration::from_secs(2)))
}
