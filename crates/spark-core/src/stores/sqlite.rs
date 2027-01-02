//! Poison-tolerant WAL-mode SQLite frecency store with write-through in-memory caching.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use anyhow::Context;
use rusqlite::{Connection, params};

use super::io::lock_poison_tolerant;
pub use super::sqlite_conn::{
    DEFAULT_SQLITE_BUSY_TIMEOUT_MS, open_wal_sqlite, validate_sqlite_db_path,
};
use super::sqlite_conn::{
    configure_pragmas, is_sqlite_corruption_anyhow, open_wal_sqlite_fresh,
    quarantine_corrupt_sqlite,
};

const MIN_LATCH_CONSECUTIVE: u32 = 2;

/// One persisted `(item_id, query_norm)` frecency record backed by WAL SQLite.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SqliteFrecencyRecord {
    pub item_id: String,
    pub query_norm: String,
    pub launch_count: u32,
    pub consecutive_count: u32,
    pub last_used_ms: i64,
}

struct FrecencyState {
    path: Option<PathBuf>,
    conn: Connection,
    rows: HashMap<(String, String), SqliteFrecencyRecord>,
    totals: HashMap<String, u32>,
}

/// Poison-tolerant WAL SQLite frecency store with zero per-keystroke SQL queries.
pub struct SqliteFrecencyStore {
    state: Mutex<FrecencyState>,
}

impl SqliteFrecencyStore {
    /// Opens `<path>` in WAL mode with symlink rejection and automatic corrupt-DB quarantine.
    pub fn open(path: &Path) -> anyhow::Result<Self> {
        let mut conn = open_wal_sqlite(path, DEFAULT_SQLITE_BUSY_TIMEOUT_MS)?;
        let (rows, totals) = match init_and_load(&conn) {
            Ok(loaded) => loaded,
            Err(err) if is_sqlite_corruption_anyhow(&err) => {
                drop(conn);
                quarantine_corrupt_sqlite(path)?;
                conn = open_wal_sqlite_fresh(path, DEFAULT_SQLITE_BUSY_TIMEOUT_MS)?;
                init_and_load(&conn)?
            }
            Err(err) => return Err(err),
        };
        Ok(Self {
            state: Mutex::new(FrecencyState {
                path: Some(path.to_path_buf()),
                conn,
                rows,
                totals,
            }),
        })
    }

    /// Opens an isolated in-memory SQLite frecency store without panicking.
    pub fn open_in_memory() -> anyhow::Result<Self> {
        let conn = Connection::open_in_memory().context("open in-memory SQLite frecency store")?;
        configure_pragmas(&conn, false, DEFAULT_SQLITE_BUSY_TIMEOUT_MS)?;
        init_frecency_schema(&conn)?;
        Ok(Self {
            state: Mutex::new(FrecencyState {
                path: None,
                conn,
                rows: HashMap::new(),
                totals: HashMap::new(),
            }),
        })
    }

    /// Records an activation write-through into memory and WAL SQLite.
    pub fn record_at(&self, query_raw: &str, item_id: &str, now_ms: i64) -> anyhow::Result<()> {
        let item_id = item_id.trim();
        if item_id.is_empty() {
            return Ok(());
        }
        let query_norm = query_raw.trim().to_lowercase();
        let mut guard = lock_poison_tolerant(&self.state);
        if !query_norm.is_empty() {
            for ((existing_item, existing_query), row) in &mut guard.rows {
                if existing_query == &query_norm && existing_item != item_id {
                    row.consecutive_count = 0;
                }
            }
        }
        let key = (item_id.to_owned(), query_norm.clone());
        let record = match guard.rows.get_mut(&key) {
            Some(existing) => {
                existing.launch_count = existing.launch_count.saturating_add(1);
                if !query_norm.is_empty() {
                    existing.consecutive_count = existing.consecutive_count.saturating_add(1);
                }
                existing.last_used_ms = now_ms;
                existing.clone()
            }
            None => {
                let created = SqliteFrecencyRecord {
                    item_id: item_id.to_owned(),
                    query_norm,
                    launch_count: 1,
                    consecutive_count: u32::from(!key.1.is_empty()),
                    last_used_ms: now_ms,
                };
                guard.rows.insert(key, created.clone());
                created
            }
        };
        let total = guard.totals.entry(item_id.to_owned()).or_insert(0);
        *total = total.saturating_add(1);
        persist_or_heal(&mut guard, &record)
    }

    /// O(1) in-memory launch count lookup (zero SQL queries on keystroke hot paths).
    pub fn usage_count(&self, item_id: &str) -> u32 {
        let guard = lock_poison_tolerant(&self.state);
        guard.totals.get(item_id.trim()).copied().unwrap_or(0)
    }

    /// Clones the pre-aggregated in-memory usage map for `rank_items_smart` without SQL I/O.
    pub fn usage_counts(&self) -> HashMap<String, u32> {
        lock_poison_tolerant(&self.state).totals.clone()
    }

    /// Resolves a 2-consecutive-launch latched item ID from the in-memory snapshot.
    pub fn latched_item(&self, query_raw: &str) -> Option<String> {
        let query_norm = query_raw.trim().to_lowercase();
        if query_norm.is_empty() {
            return None;
        }
        let guard = lock_poison_tolerant(&self.state);
        guard
            .rows
            .values()
            .filter(|r| r.query_norm == query_norm && r.consecutive_count >= MIN_LATCH_CONSECUTIVE)
            .max_by(|a, b| {
                a.consecutive_count
                    .cmp(&b.consecutive_count)
                    .then_with(|| a.last_used_ms.cmp(&b.last_used_ms))
                    .then_with(|| b.item_id.cmp(&a.item_id))
            })
            .map(|r| r.item_id.clone())
    }

    /// Active SQLite `journal_mode` reported by the underlying connection.
    pub fn journal_mode(&self) -> anyhow::Result<String> {
        let guard = lock_poison_tolerant(&self.state);
        let mode: String = guard
            .conn
            .query_row("PRAGMA journal_mode;", [], |row| row.get(0))
            .context("query SQLite journal_mode")?;
        Ok(mode.to_ascii_lowercase())
    }

    /// Active SQLite `busy_timeout` in milliseconds reported by the underlying connection.
    pub fn busy_timeout_ms(&self) -> anyhow::Result<i64> {
        let guard = lock_poison_tolerant(&self.state);
        guard
            .conn
            .query_row("PRAGMA busy_timeout;", [], |row| row.get(0))
            .context("query SQLite busy_timeout")
    }
}

fn init_frecency_schema(conn: &Connection) -> anyhow::Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS frecency (
             item_id TEXT NOT NULL,
             query_norm TEXT NOT NULL,
             launch_count INTEGER NOT NULL DEFAULT 0,
             consecutive_count INTEGER NOT NULL DEFAULT 0,
             last_used_ms INTEGER NOT NULL DEFAULT 0,
             PRIMARY KEY (item_id, query_norm)
         );
         CREATE INDEX IF NOT EXISTS idx_frecency_query ON frecency(query_norm);",
    )
    .context("initialize frecency schema")
}

type LoadedFrecency = (
    HashMap<(String, String), SqliteFrecencyRecord>,
    HashMap<String, u32>,
);

fn init_and_load(conn: &Connection) -> anyhow::Result<LoadedFrecency> {
    init_frecency_schema(conn)?;
    let mut stmt = conn
        .prepare(
            "SELECT item_id, query_norm, launch_count, consecutive_count, last_used_ms FROM frecency",
        )
        .context("prepare frecency load")?;
    let mapped = stmt
        .query_map([], |row| {
            let launches: i64 = row.get(2)?;
            let consec: i64 = row.get(3)?;
            Ok(SqliteFrecencyRecord {
                item_id: row.get(0)?,
                query_norm: row.get(1)?,
                launch_count: u32::try_from(launches.max(0)).unwrap_or(u32::MAX),
                consecutive_count: u32::try_from(consec.max(0)).unwrap_or(u32::MAX),
                last_used_ms: row.get(4)?,
            })
        })
        .context("query frecency rows")?;

    let mut rows = HashMap::new();
    let mut totals: HashMap<String, u32> = HashMap::new();
    for item in mapped {
        let rec = item.context("decode frecency row")?;
        let entry = totals.entry(rec.item_id.clone()).or_insert(0);
        *entry = entry.saturating_add(rec.launch_count);
        rows.insert((rec.item_id.clone(), rec.query_norm.clone()), rec);
    }
    Ok((rows, totals))
}

fn persist_or_heal(state: &mut FrecencyState, rec: &SqliteFrecencyRecord) -> anyhow::Result<()> {
    match write_record(&mut state.conn, rec) {
        Ok(()) => Ok(()),
        Err(err) if is_sqlite_corruption_anyhow(&err) => {
            let Some(path) = state.path.clone() else {
                return Err(err);
            };
            quarantine_corrupt_sqlite(&path)?;
            let mut fresh = open_wal_sqlite_fresh(&path, DEFAULT_SQLITE_BUSY_TIMEOUT_MS)?;
            init_frecency_schema(&fresh)?;
            for existing in state.rows.values() {
                write_record(&mut fresh, existing)?;
            }
            state.conn = fresh;
            Ok(())
        }
        Err(err) => Err(err),
    }
}

fn write_record(conn: &mut Connection, rec: &SqliteFrecencyRecord) -> anyhow::Result<()> {
    let tx = conn.transaction().context("begin frecency transaction")?;
    if !rec.query_norm.is_empty() {
        tx.execute(
            "UPDATE frecency SET consecutive_count = 0
             WHERE query_norm = ?1 AND item_id != ?2 AND consecutive_count != 0",
            params![rec.query_norm, rec.item_id],
        )
        .context("reset competing latch counts")?;
    }
    tx.execute(
        "INSERT INTO frecency (item_id, query_norm, launch_count, consecutive_count, last_used_ms)
         VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT(item_id, query_norm) DO UPDATE SET
             launch_count = excluded.launch_count,
             consecutive_count = excluded.consecutive_count,
             last_used_ms = excluded.last_used_ms",
        params![
            rec.item_id,
            rec.query_norm,
            i64::from(rec.launch_count),
            i64::from(rec.consecutive_count),
            rec.last_used_ms,
        ],
    )
    .context("upsert frecency row")?;
    tx.commit().context("commit frecency transaction")
}
