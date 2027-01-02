//! Bounded, read-optimized in-memory application icon cache.
//!
//! Warm lookups borrow `&str` directly under `RwLock::read()`, avoiding filesystem
//! `stat()` probes and path normalization allocations on every launcher keystroke.

use std::collections::HashMap;
use std::time::{Duration, Instant};

pub(super) const MAX_POSITIVE_CACHE_ENTRIES: usize = 1024;
pub(super) const MAX_NEGATIVE_CACHE_ENTRIES: usize = 256;
pub(super) const NEGATIVE_CACHE_TTL: Duration = Duration::from_secs(15);

#[derive(Debug, Clone, PartialEq, Eq)]
enum CacheEntry {
    Hit { path: String, seq: u64 },
    Miss { expires_at: Instant, seq: u64 },
}

#[derive(Debug)]
pub(super) struct IconCache {
    entries: HashMap<String, CacheEntry>,
    positive_count: usize,
    negative_count: usize,
    next_seq: u64,
    max_positive: usize,
    max_negative: usize,
    negative_ttl: Duration,
}

impl IconCache {
    pub(super) fn new() -> Self {
        Self::with_limits(
            MAX_POSITIVE_CACHE_ENTRIES,
            MAX_NEGATIVE_CACHE_ENTRIES,
            NEGATIVE_CACHE_TTL,
        )
    }

    pub(super) fn with_limits(
        max_positive: usize,
        max_negative: usize,
        negative_ttl: Duration,
    ) -> Self {
        Self {
            entries: HashMap::new(),
            positive_count: 0,
            negative_count: 0,
            next_seq: 1,
            max_positive,
            max_negative,
            negative_ttl,
        }
    }

    /// Zero-allocation `&str` lookup. Returns `Some("")` on an unexpired negative entry.
    pub(super) fn get<'a>(&'a self, key: &str, now: Instant) -> Option<&'a str> {
        match self.entries.get(key)? {
            CacheEntry::Hit { path, .. } => Some(path.as_str()),
            CacheEntry::Miss { expires_at, .. } if now < *expires_at => Some(""),
            CacheEntry::Miss { .. } => None,
        }
    }

    pub(super) fn positive_value(&self, key: &str) -> Option<String> {
        match self.entries.get(key) {
            Some(CacheEntry::Hit { path, .. }) => Some(path.clone()),
            _ => None,
        }
    }

    pub(super) fn insert_hit(&mut self, key: String, path: String) -> String {
        if path.is_empty() {
            return path;
        }
        match self.entries.get(&key) {
            Some(CacheEntry::Hit { path: existing, .. }) => return existing.clone(),
            Some(CacheEntry::Miss { .. }) => {
                self.entries.remove(&key);
                self.negative_count = self.negative_count.saturating_sub(1);
            }
            None => {}
        }
        if self.max_positive == 0 {
            return path;
        }
        while self.positive_count >= self.max_positive {
            if !self.evict_oldest_positive() {
                break;
            }
        }
        let seq = self.bump_seq();
        self.entries.insert(
            key,
            CacheEntry::Hit {
                path: path.clone(),
                seq,
            },
        );
        self.positive_count += 1;
        path
    }

    pub(super) fn insert_miss(&mut self, key: String, now: Instant) {
        if matches!(self.entries.get(&key), Some(CacheEntry::Hit { .. })) {
            return;
        }
        let expires_at = now + self.negative_ttl;
        let next_seq = self.bump_seq();
        if let Some(CacheEntry::Miss {
            expires_at: slot_exp,
            seq: slot_seq,
        }) = self.entries.get_mut(&key)
        {
            *slot_exp = expires_at;
            *slot_seq = next_seq;
            return;
        }
        if self.max_negative == 0 {
            return;
        }
        if self.negative_count >= self.max_negative {
            self.sweep_expired_misses(now);
        }
        while self.negative_count >= self.max_negative {
            if !self.evict_oldest_negative() {
                break;
            }
        }
        self.entries.insert(
            key,
            CacheEntry::Miss {
                expires_at,
                seq: next_seq,
            },
        );
        self.negative_count += 1;
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub(super) const fn counts(&self) -> (usize, usize) {
        (self.positive_count, self.negative_count)
    }

    fn bump_seq(&mut self) -> u64 {
        let seq = self.next_seq;
        self.next_seq = self.next_seq.wrapping_add(1);
        seq
    }

    fn sweep_expired_misses(&mut self, now: Instant) {
        self.entries.retain(|_, entry| match entry {
            CacheEntry::Hit { .. } => true,
            CacheEntry::Miss { expires_at, .. } => *expires_at > now,
        });
        self.negative_count = self
            .entries
            .values()
            .filter(|entry| matches!(entry, CacheEntry::Miss { .. }))
            .count();
    }

    fn evict_oldest_positive(&mut self) -> bool {
        let oldest = self
            .entries
            .iter()
            .filter_map(|(k, v)| match v {
                CacheEntry::Hit { seq, .. } => Some((k, *seq)),
                CacheEntry::Miss { .. } => None,
            })
            .min_by_key(|(_, seq)| *seq)
            .map(|(k, _)| k.clone());
        if let Some(key) = oldest {
            self.entries.remove(&key);
            self.positive_count = self.positive_count.saturating_sub(1);
            true
        } else {
            false
        }
    }

    fn evict_oldest_negative(&mut self) -> bool {
        let oldest = self
            .entries
            .iter()
            .filter_map(|(k, v)| match v {
                CacheEntry::Miss { seq, .. } => Some((k, *seq)),
                CacheEntry::Hit { .. } => None,
            })
            .min_by_key(|(_, seq)| *seq)
            .map(|(k, _)| k.clone());
        if let Some(key) = oldest {
            self.entries.remove(&key);
            self.negative_count = self.negative_count.saturating_sub(1);
            true
        } else {
            false
        }
    }
}
