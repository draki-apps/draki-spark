//! SQLite schema, pragmas, and persistence helpers for [`super::store::QueryHistoryStore`].

use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::Context;
use rusqlite::{Connection, params};

use super::store::QueryHistoryEntry;

pub(crate) const HISTORY_FILE_NAME: &str = "query_history.sqlite";

pub(crate) fn now_unix_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|dur| i64::try_from(dur.as_millis()).ok())
        .unwrap_or(0)
}

pub(crate) fn default_history_data_dir() -> Option<PathBuf> {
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
    dirs::data_dir().map(|dir| dir.join("spark"))
}

pub(crate) fn init_schema(conn: &Connection, wal: bool) -> anyhow::Result<()> {
    if wal {
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA synchronous = NORMAL;
             PRAGMA busy_timeout = 2000;",
        )
        .context("failed to configure query history SQLite pragmas")?;
    }
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS query_history (
             id INTEGER PRIMARY KEY,
             query TEXT NOT NULL,
             query_norm TEXT NOT NULL UNIQUE,
             trigger_kind TEXT,
             use_count INTEGER NOT NULL DEFAULT 1,
             last_used_ms INTEGER NOT NULL DEFAULT 0,
             created_ms INTEGER NOT NULL DEFAULT 0
         );
         CREATE INDEX IF NOT EXISTS idx_query_history_last_used
             ON query_history(last_used_ms DESC, id DESC);",
    )
    .context("failed to initialize query history SQLite schema")?;
    Ok(())
}

pub(crate) fn load_all_rows(conn: &Connection) -> anyhow::Result<Vec<QueryHistoryEntry>> {
    let mut stmt = conn
        .prepare(
            "SELECT id, query, query_norm, trigger_kind, use_count, last_used_ms, created_ms
             FROM query_history
             ORDER BY last_used_ms DESC, id DESC",
        )
        .context("failed to prepare query history load")?;
    let iter = stmt
        .query_map([], |row| {
            let count_raw: i64 = row.get(4)?;
            Ok(QueryHistoryEntry {
                id: row.get(0)?,
                query: row.get(1)?,
                query_norm: row.get(2)?,
                trigger_kind: row.get(3)?,
                use_count: u32::try_from(count_raw.max(0)).unwrap_or(u32::MAX),
                last_used_ms: row.get(5)?,
                created_ms: row.get(6)?,
            })
        })
        .context("failed to query query_history rows")?;
    let mut rows = Vec::new();
    for item in iter {
        rows.push(item.context("failed to decode query_history row")?);
    }
    Ok(rows)
}

pub(crate) fn persist_upsert(
    conn: &mut Connection,
    entry: &QueryHistoryEntry,
) -> anyhow::Result<()> {
    conn.execute(
        "INSERT INTO query_history (id, query, query_norm, trigger_kind, use_count, last_used_ms, created_ms)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
         ON CONFLICT(query_norm) DO UPDATE SET
             query = excluded.query,
             trigger_kind = excluded.trigger_kind,
             use_count = excluded.use_count,
             last_used_ms = excluded.last_used_ms",
        params![
            entry.id,
            entry.query,
            entry.query_norm,
            entry.trigger_kind,
            i64::from(entry.use_count),
            entry.last_used_ms,
            entry.created_ms,
        ],
    )
    .context("upsert query history row")?;
    Ok(())
}

pub(crate) fn delete_ids_sql(conn: &mut Connection, ids: &[i64]) -> anyhow::Result<()> {
    let tx = conn
        .transaction()
        .context("begin history prune transaction")?;
    for id in ids {
        tx.execute("DELETE FROM query_history WHERE id = ?1", params![id])?;
    }
    tx.commit().context("commit history prune transaction")?;
    Ok(())
}
