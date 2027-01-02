//! Persistent SQLite-backed frecency and 2-consecutive-launch keyword latches.
//!
//! Stores `(item_id, query_norm, launch_count, consecutive_count, last_used_ms)` in
//! `<data_dir>/frecency.sqlite` (or in-memory for tests) with an indexed RAM arena
//! and 1-second-bucketed decayed usage cache so Tier-1 keystrokes run with zero I/O and
//! zero per-keystroke map/decay allocations.

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};

use anyhow::Context;
use rusqlite::Connection;

use super::frecency_sql::{
    FRECENCY_FILE_NAME, compute_top_item_ids, compute_usage_counts, default_frecency_data_dir,
    init_schema, load_all_rows, normalize_query_cow, now_unix_ms, persist_activation,
};

/// Minimum consecutive launches for the same normalized query before an item latches.
pub const LATCH_MIN_CONSECUTIVE: u32 = 2;

/// Exponential decay half-life in days (`score * 0.5^(elapsed / 14d)`).
pub const HALF_LIFE_DAYS: f64 = 14.0;

const HALF_LIFE_MS: f64 = HALF_LIFE_DAYS * 86_400_000.0;
const USAGE_CACHE_BUCKET_MS: i64 = 1_000;

/// One persisted `(item_id, query_norm)` frecency row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FrecencyEntry {
    pub item_id: String,
    pub query_norm: String,
    pub launch_count: u32,
    pub consecutive_count: u32,
    pub last_used_ms: i64,
}

#[derive(Default)]
struct FrecencyInner {
    conn: Option<Connection>,
    rows: Vec<FrecencyEntry>,
    index_by_key: HashMap<(String, String), usize>,
    indices_by_query: HashMap<String, Vec<usize>>,
    usage_cache: Option<(i64, Arc<HashMap<String, u32>>)>,
    top_ids_cache: Option<(i64, usize, Arc<[String]>)>,
}

impl FrecencyInner {
    fn from_loaded(conn: Option<Connection>, loaded: Vec<FrecencyEntry>) -> Self {
        let mut inner = Self {
            conn,
            rows: Vec::with_capacity(loaded.len()),
            index_by_key: HashMap::with_capacity(loaded.len()),
            indices_by_query: HashMap::new(),
            usage_cache: None,
            top_ids_cache: None,
        };
        for entry in loaded {
            let key = (entry.item_id.clone(), entry.query_norm.clone());
            if let Some(&idx) = inner.index_by_key.get(&key) {
                inner.rows[idx] = entry;
            } else {
                let idx = inner.rows.len();
                if !entry.query_norm.is_empty() {
                    inner
                        .indices_by_query
                        .entry(entry.query_norm.clone())
                        .or_default()
                        .push(idx);
                }
                inner.index_by_key.insert(key, idx);
                inner.rows.push(entry);
            }
        }
        inner
    }

    fn invalidate_caches(&mut self) {
        self.usage_cache = None;
        self.top_ids_cache = None;
    }
}

/// Thread-safe persistent SQLite frecency and 2-launch latch store.
pub struct FrecencyStore {
    inner: Mutex<FrecencyInner>,
}

impl FrecencyStore {
    /// Opens or creates `<path>` (`frecency.sqlite`) in WAL mode and loads rows into memory.
    pub fn open(path: &Path) -> anyhow::Result<Self> {
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent).with_context(|| {
                format!("failed to create frecency directory {}", parent.display())
            })?;
        }
        let conn = Connection::open(path)
            .with_context(|| format!("failed to open frecency database {}", path.display()))?;
        init_schema(&conn, true)?;
        let rows = load_all_rows(&conn)?;
        Ok(Self {
            inner: Mutex::new(FrecencyInner::from_loaded(Some(conn), rows)),
        })
    }

    /// Opens an isolated in-memory SQLite frecency store for deterministic tests without panicking.
    pub fn in_memory() -> Self {
        let conn = Connection::open_in_memory()
            .ok()
            .filter(|c| init_schema(c, false).is_ok());
        Self {
            inner: Mutex::new(FrecencyInner::from_loaded(conn, Vec::new())),
        }
    }

    /// Opens `<data_dir>/frecency.sqlite`, falling back to [`Self::in_memory`] when unavailable
    /// or when running under headless / BDD test fixtures without an explicit `SPARK_DATA_DIR`.
    pub fn open_default() -> Self {
        let Some(data_dir) = default_frecency_data_dir() else {
            return Self::in_memory();
        };
        Self::open(&data_dir.join(FRECENCY_FILE_NAME)).unwrap_or_else(|_| Self::in_memory())
    }

    /// Normalizes a query string for latch lookup and persistence (UTF-8 bounded to 1 KiB).
    pub fn normalize_query(query: &str) -> String {
        normalize_query_cow(query).into_owned()
    }

    /// Records one activation at the current wall-clock millisecond timestamp.
    pub fn record(&self, query_raw: &str, item_id: &str) {
        self.record_at(query_raw, item_id, now_unix_ms());
    }

    /// Records one activation at an explicit timestamp `now_ms` (deterministic in tests).
    pub fn record_at(&self, query_raw: &str, item_id: &str, now_ms: i64) {
        let item_id = item_id.trim();
        if item_id.is_empty() {
            return;
        }
        let query_norm = Self::normalize_query(query_raw);
        let mut guard = self.lock();
        let inner = &mut *guard;
        inner.invalidate_caches();
        if !query_norm.is_empty()
            && let Some(siblings) = inner.indices_by_query.get(&query_norm)
        {
            for &idx in siblings {
                if inner.rows[idx].item_id != item_id {
                    inner.rows[idx].consecutive_count = 0;
                }
            }
        }
        let key = (item_id.to_string(), query_norm.clone());
        let next = if let Some(&idx) = inner.index_by_key.get(&key) {
            let entry = &mut inner.rows[idx];
            entry.launch_count = entry.launch_count.saturating_add(1);
            if !query_norm.is_empty() {
                entry.consecutive_count = entry.consecutive_count.saturating_add(1);
            }
            entry.last_used_ms = now_ms;
            entry.clone()
        } else {
            let idx = inner.rows.len();
            let created = FrecencyEntry {
                item_id: item_id.to_string(),
                query_norm: query_norm.clone(),
                launch_count: 1,
                consecutive_count: u32::from(!query_norm.is_empty()),
                last_used_ms: now_ms,
            };
            inner.index_by_key.insert(key, idx);
            if !query_norm.is_empty() {
                inner
                    .indices_by_query
                    .entry(query_norm)
                    .or_default()
                    .push(idx);
            }
            inner.rows.push(created.clone());
            created
        };
        if let Some(conn) = inner.conn.as_mut() {
            let _ = persist_activation(conn, &next);
        }
    }

    /// Inspects a stored `(item_id, query_norm)` entry, if present.
    pub fn entry(&self, query_raw: &str, item_id: &str) -> Option<FrecencyEntry> {
        let key = (item_id.trim().to_string(), Self::normalize_query(query_raw));
        let guard = self.lock();
        guard
            .index_by_key
            .get(&key)
            .map(|&idx| guard.rows[idx].clone())
    }

    /// Returns the latched `item_id` for `query_raw` if an item has at least
    /// [`LATCH_MIN_CONSECUTIVE`] consecutive launches on that normalized query.
    pub fn latched_item(&self, query_raw: &str) -> Option<String> {
        self.latched_item_at(query_raw, now_unix_ms())
    }

    /// Deterministic variant of [`Self::latched_item`] evaluated at `now_ms`.
    pub fn latched_item_at(&self, query_raw: &str, now_ms: i64) -> Option<String> {
        let query_norm = normalize_query_cow(query_raw);
        if query_norm.is_empty() {
            return None;
        }
        let guard = self.lock();
        let indices = guard.indices_by_query.get(query_norm.as_ref())?;
        let mut best: Option<(&FrecencyEntry, f64)> = None;
        for &idx in indices {
            let entry = &guard.rows[idx];
            if entry.consecutive_count < LATCH_MIN_CONSECUTIVE {
                continue;
            }
            let decayed = decayed_weight(entry.launch_count, entry.last_used_ms, now_ms);
            let better = match best {
                None => true,
                Some((prev, prev_score)) => {
                    entry.consecutive_count > prev.consecutive_count
                        || (entry.consecutive_count == prev.consecutive_count
                            && (decayed > prev_score
                                || ((decayed - prev_score).abs() <= f64::EPSILON
                                    && (entry.last_used_ms > prev.last_used_ms
                                        || (entry.last_used_ms == prev.last_used_ms
                                            && entry.item_id < prev.item_id)))))
                }
            };
            if better {
                best = Some((entry, decayed));
            }
        }
        best.map(|(entry, _)| entry.item_id.clone())
    }

    /// Decayed frecency score for `item_id` across all queries at the current timestamp.
    pub fn item_score(&self, item_id: &str) -> f64 {
        self.item_score_at(item_id, now_unix_ms())
    }

    /// Decayed frecency score for `item_id` across all queries at `now_ms`.
    pub fn item_score_at(&self, item_id: &str, now_ms: i64) -> f64 {
        let target = item_id.trim();
        let guard = self.lock();
        guard
            .rows
            .iter()
            .filter(|entry| entry.item_id == target)
            .map(|entry| decayed_weight(entry.launch_count, entry.last_used_ms, now_ms))
            .sum()
    }

    /// Shared 1s-bucketed `Arc<HashMap<String, u32>>` snapshot for zero-alloc Tier-1 keystrokes.
    pub(super) fn shared_usage_counts(&self) -> Arc<HashMap<String, u32>> {
        let now_ms = now_unix_ms();
        let bucket = now_ms.div_euclid(USAGE_CACHE_BUCKET_MS);
        let mut guard = self.lock();
        if let Some((cached_bucket, ref shared)) = guard.usage_cache
            && cached_bucket == bucket
        {
            return Arc::clone(shared);
        }
        let computed = Arc::new(compute_usage_counts(&guard.rows, now_ms));
        guard.usage_cache = Some((bucket, Arc::clone(&computed)));
        computed
    }

    /// Decayed effective launch counts per `item_id` for `rank_items_smart`.
    pub fn usage_counts(&self) -> HashMap<String, u32> {
        (*self.shared_usage_counts()).clone()
    }

    /// Deterministic variant of [`Self::usage_counts`] evaluated at `now_ms`.
    pub fn usage_counts_at(&self, now_ms: i64) -> HashMap<String, u32> {
        compute_usage_counts(&self.lock().rows, now_ms)
    }

    /// Shared 1s-bucketed top item IDs for zero-alloc empty-state rendering.
    pub(super) fn shared_top_item_ids(&self, limit: usize) -> Arc<[String]> {
        if limit == 0 {
            return Arc::from([]);
        }
        let now_ms = now_unix_ms();
        let bucket = now_ms.div_euclid(USAGE_CACHE_BUCKET_MS);
        let mut guard = self.lock();
        if let Some((cached_bucket, cached_limit, ref shared)) = guard.top_ids_cache
            && cached_bucket == bucket
            && cached_limit == limit
        {
            return Arc::clone(shared);
        }
        let ids: Arc<[String]> = Arc::from(compute_top_item_ids(&guard.rows, limit, now_ms));
        guard.top_ids_cache = Some((bucket, limit, Arc::clone(&ids)));
        ids
    }

    /// Top `limit` item IDs ranked by 14-day exponentially decayed frecency.
    pub fn top_item_ids(&self, limit: usize) -> Vec<String> {
        self.shared_top_item_ids(limit).to_vec()
    }

    /// Deterministic variant of [`Self::top_item_ids`] evaluated at `now_ms`.
    pub fn top_item_ids_at(&self, limit: usize, now_ms: i64) -> Vec<String> {
        compute_top_item_ids(&self.lock().rows, limit, now_ms)
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, FrecencyInner> {
        self.inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

/// Computes `launch_count * 0.5^(max(0, now_ms - last_used_ms) / 14d)`.
pub fn decayed_weight(launch_count: u32, last_used_ms: i64, now_ms: i64) -> f64 {
    if launch_count == 0 {
        return 0.0;
    }
    let elapsed_ms = (now_ms.saturating_sub(last_used_ms)).max(0) as f64;
    let factor = 0.5_f64.powf(elapsed_ms / HALF_LIFE_MS);
    f64::from(launch_count) * factor
}
