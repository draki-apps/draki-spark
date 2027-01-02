//! Persistent SQLite-backed frecency and 2-consecutive-launch keyword latches.
//!
//! Stores `(item_id, query_norm, launch_count, consecutive_count, last_used_ms)` in
//! `<data_dir>/frecency.sqlite` (or in-memory for tests) with an in-memory snapshot cache
//! so search and empty-state reads stay 0ms and zero-I/O while activations persist across
//! restarts and `reload_apps()`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::Context;
use rusqlite::{Connection, params};

/// Minimum consecutive launches for the same normalized query before an item latches.
pub const LATCH_MIN_CONSECUTIVE: u32 = 2;

/// Exponential decay half-life in days (`score * 0.5^(elapsed / 14d)`).
pub const HALF_LIFE_DAYS: f64 = 14.0;

const HALF_LIFE_MS: f64 = HALF_LIFE_DAYS * 86_400_000.0;
const FRECENCY_FILE_NAME: &str = "frecency.sqlite";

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
    rows: HashMap<(String, String), FrecencyEntry>,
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
            inner: Mutex::new(FrecencyInner {
                conn: Some(conn),
                rows,
            }),
        })
    }

    /// Opens an isolated in-memory SQLite frecency store for deterministic tests.
    pub fn in_memory() -> Self {
        let conn = Connection::open_in_memory().expect("open in-memory frecency sqlite");
        init_schema(&conn, false).expect("initialize in-memory frecency schema");
        Self {
            inner: Mutex::new(FrecencyInner {
                conn: Some(conn),
                rows: HashMap::new(),
            }),
        }
    }

    /// Opens `<data_dir>/frecency.sqlite`, falling back to [`Self::in_memory`] when unavailable
    /// or when running under headless / BDD test fixtures without an explicit `SPARK_DATA_DIR`.
    pub fn open_default() -> Self {
        let Some(data_dir) = default_frecency_data_dir() else {
            return Self::in_memory();
        };
        match Self::open(&data_dir.join(FRECENCY_FILE_NAME)) {
            Ok(store) => store,
            Err(_) => Self::in_memory(),
        }
    }

    /// Normalizes a query string for latch lookup and persistence.
    pub fn normalize_query(query: &str) -> String {
        query.trim().to_lowercase()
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
        if !query_norm.is_empty() {
            for ((existing_item, existing_query), entry) in &mut guard.rows {
                if existing_query == &query_norm && existing_item != item_id {
                    entry.consecutive_count = 0;
                }
            }
        }
        let key = (item_id.to_string(), query_norm.clone());
        let next = match guard.rows.get_mut(&key) {
            Some(entry) => {
                entry.launch_count = entry.launch_count.saturating_add(1);
                if !query_norm.is_empty() {
                    entry.consecutive_count = entry.consecutive_count.saturating_add(1);
                }
                entry.last_used_ms = now_ms;
                entry.clone()
            }
            None => {
                let created = FrecencyEntry {
                    item_id: item_id.to_string(),
                    query_norm: query_norm.clone(),
                    launch_count: 1,
                    consecutive_count: u32::from(!query_norm.is_empty()),
                    last_used_ms: now_ms,
                };
                guard.rows.insert(key, created.clone());
                created
            }
        };
        if let Some(conn) = guard.conn.as_mut() {
            let _ = persist_activation(conn, &next);
        }
    }

    /// Inspects a stored `(item_id, query_norm)` entry, if present.
    pub fn entry(&self, query_raw: &str, item_id: &str) -> Option<FrecencyEntry> {
        let key = (item_id.trim().to_string(), Self::normalize_query(query_raw));
        self.lock().rows.get(&key).cloned()
    }

    /// Returns the latched `item_id` for `query_raw` if an item has at least
    /// [`LATCH_MIN_CONSECUTIVE`] consecutive launches on that normalized query.
    pub fn latched_item(&self, query_raw: &str) -> Option<String> {
        self.latched_item_at(query_raw, now_unix_ms())
    }

    /// Deterministic variant of [`Self::latched_item`] evaluated at `now_ms`.
    pub fn latched_item_at(&self, query_raw: &str, now_ms: i64) -> Option<String> {
        let query_norm = Self::normalize_query(query_raw);
        if query_norm.is_empty() {
            return None;
        }
        let guard = self.lock();
        let mut best: Option<(&FrecencyEntry, f64)> = None;
        for entry in guard.rows.values() {
            if entry.query_norm != query_norm || entry.consecutive_count < LATCH_MIN_CONSECUTIVE {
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
            .values()
            .filter(|entry| entry.item_id == target)
            .map(|entry| decayed_weight(entry.launch_count, entry.last_used_ms, now_ms))
            .sum()
    }

    /// Decayed effective launch counts per `item_id` for `rank_items_smart`.
    pub fn usage_counts(&self) -> HashMap<String, u32> {
        self.usage_counts_at(now_unix_ms())
    }

    /// Deterministic variant of [`Self::usage_counts`] evaluated at `now_ms`.
    pub fn usage_counts_at(&self, now_ms: i64) -> HashMap<String, u32> {
        let totals = self.aggregated_scores_at(now_ms);
        let mut counts = HashMap::with_capacity(totals.len());
        for (item_id, (score, _)) in totals {
            let rounded = score.round().clamp(0.0, f64::from(u32::MAX)) as u32;
            if rounded > 0 {
                counts.insert(item_id, rounded);
            }
        }
        counts
    }

    /// Top `limit` item IDs ranked by 14-day exponentially decayed frecency.
    pub fn top_item_ids(&self, limit: usize) -> Vec<String> {
        self.top_item_ids_at(limit, now_unix_ms())
    }

    /// Deterministic variant of [`Self::top_item_ids`] evaluated at `now_ms`.
    pub fn top_item_ids_at(&self, limit: usize, now_ms: i64) -> Vec<String> {
        if limit == 0 {
            return Vec::new();
        }
        let mut ranked: Vec<(String, f64, i64)> = self
            .aggregated_scores_at(now_ms)
            .into_iter()
            .filter(|(_, (score, _))| *score >= 0.05)
            .map(|(id, (score, last_ms))| (id, score, last_ms))
            .collect();
        ranked.sort_by(|left, right| {
            right
                .1
                .total_cmp(&left.1)
                .then_with(|| right.2.cmp(&left.2))
                .then_with(|| left.0.cmp(&right.0))
        });
        ranked.truncate(limit);
        ranked.into_iter().map(|(id, _, _)| id).collect()
    }

    fn aggregated_scores_at(&self, now_ms: i64) -> HashMap<String, (f64, i64)> {
        let guard = self.lock();
        let mut totals: HashMap<String, (f64, i64)> = HashMap::new();
        for entry in guard.rows.values() {
            let weight = decayed_weight(entry.launch_count, entry.last_used_ms, now_ms);
            let slot = totals.entry(entry.item_id.clone()).or_insert((0.0, 0));
            slot.0 += weight;
            slot.1 = slot.1.max(entry.last_used_ms);
        }
        totals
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

pub(super) fn default_frecency_data_dir() -> Option<PathBuf> {
    if let Ok(override_dir) = std::env::var("SPARK_DATA_DIR")
        && !override_dir.trim().is_empty()
    {
        return Some(PathBuf::from(override_dir));
    }
    if cfg!(test)
        || crate::bdd_fixture::active().is_some()
        || std::env::var_os("SPARK_TEST_HEADLESS").is_some()
    {
        return None;
    }
    if let Some(dir) = dirs::data_dir() {
        return Some(dir.join("spark"));
    }
    Some(super::default_spark_config_dir())
}

fn now_unix_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|dur| i64::try_from(dur.as_millis()).ok())
        .unwrap_or(0)
}

fn init_schema(conn: &Connection, wal: bool) -> anyhow::Result<()> {
    if wal {
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA synchronous = NORMAL;
             PRAGMA busy_timeout = 2000;",
        )
        .context("failed to configure frecency SQLite pragmas")?;
    }
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS frecency (
             item_id TEXT NOT NULL,
             query_norm TEXT NOT NULL,
             launch_count INTEGER NOT NULL DEFAULT 0,
             consecutive_count INTEGER NOT NULL DEFAULT 0,
             last_used_ms INTEGER NOT NULL DEFAULT 0,
             PRIMARY KEY (item_id, query_norm)
         );
         CREATE INDEX IF NOT EXISTS idx_frecency_query ON frecency(query_norm);
         CREATE INDEX IF NOT EXISTS idx_frecency_last_used ON frecency(last_used_ms DESC);",
    )
    .context("failed to initialize frecency SQLite schema")?;
    Ok(())
}

fn load_all_rows(conn: &Connection) -> anyhow::Result<HashMap<(String, String), FrecencyEntry>> {
    let mut stmt = conn
        .prepare(
            "SELECT item_id, query_norm, launch_count, consecutive_count, last_used_ms
             FROM frecency",
        )
        .context("failed to prepare frecency load")?;
    let iter = stmt
        .query_map([], |row| {
            let launch_raw: i64 = row.get(2)?;
            let consec_raw: i64 = row.get(3)?;
            Ok(FrecencyEntry {
                item_id: row.get(0)?,
                query_norm: row.get(1)?,
                launch_count: u32::try_from(launch_raw.max(0)).unwrap_or(u32::MAX),
                consecutive_count: u32::try_from(consec_raw.max(0)).unwrap_or(u32::MAX),
                last_used_ms: row.get(4)?,
            })
        })
        .context("failed to read frecency rows")?;
    let mut map = HashMap::new();
    for row in iter {
        let entry = row.context("failed to decode frecency row")?;
        map.insert((entry.item_id.clone(), entry.query_norm.clone()), entry);
    }
    Ok(map)
}

fn persist_activation(conn: &mut Connection, entry: &FrecencyEntry) -> anyhow::Result<()> {
    let tx = conn
        .transaction()
        .context("begin frecency activation transaction")?;
    if !entry.query_norm.is_empty() {
        tx.execute(
            "UPDATE frecency
             SET consecutive_count = 0
             WHERE query_norm = ?1 AND item_id != ?2 AND consecutive_count != 0",
            params![entry.query_norm, entry.item_id],
        )
        .context("reset competing consecutive counts")?;
    }
    tx.execute(
        "INSERT INTO frecency (item_id, query_norm, launch_count, consecutive_count, last_used_ms)
         VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT(item_id, query_norm) DO UPDATE SET
             launch_count = excluded.launch_count,
             consecutive_count = excluded.consecutive_count,
             last_used_ms = excluded.last_used_ms",
        params![
            entry.item_id,
            entry.query_norm,
            i64::from(entry.launch_count),
            i64::from(entry.consecutive_count),
            entry.last_used_ms,
        ],
    )
    .context("upsert frecency entry")?;
    tx.commit().context("commit frecency transaction")?;
    Ok(())
}
