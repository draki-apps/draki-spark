//! SQLite schema, row loading, query normalization, and decayed score aggregation for [`super::frecency::FrecencyStore`].

use std::borrow::Cow;
use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::Context;
use rusqlite::{Connection, params};

use super::clamp_query_utf8;
use super::frecency::{FrecencyEntry, decayed_weight};

pub(super) const FRECENCY_FILE_NAME: &str = "frecency.sqlite";
pub(super) const MAX_FRECENCY_QUERY_BYTES: usize = 1024;

#[inline]
pub(super) fn normalize_query_cow(query: &str) -> Cow<'_, str> {
    let clamped = clamp_query_utf8(query.trim(), MAX_FRECENCY_QUERY_BYTES).trim();
    if clamped.is_empty() {
        return Cow::Borrowed("");
    }
    if clamped.is_ascii() {
        if clamped.bytes().any(|b| b.is_ascii_uppercase()) {
            Cow::Owned(clamped.to_ascii_lowercase())
        } else {
            Cow::Borrowed(clamped)
        }
    } else if clamped.chars().any(char::is_uppercase) {
        Cow::Owned(clamped.to_lowercase())
    } else {
        Cow::Borrowed(clamped)
    }
}

fn aggregated_scores<'a>(rows: &'a [FrecencyEntry], now_ms: i64) -> HashMap<&'a str, (f64, i64)> {
    let mut totals: HashMap<&'a str, (f64, i64)> = HashMap::new();
    for entry in rows {
        let weight = decayed_weight(entry.launch_count, entry.last_used_ms, now_ms);
        let slot = totals.entry(entry.item_id.as_str()).or_insert((0.0, 0));
        slot.0 += weight;
        slot.1 = slot.1.max(entry.last_used_ms);
    }
    totals
}

pub(super) fn compute_usage_counts(rows: &[FrecencyEntry], now_ms: i64) -> HashMap<String, u32> {
    if rows.is_empty() {
        return HashMap::new();
    }
    let totals = aggregated_scores(rows, now_ms);
    let mut counts = HashMap::with_capacity(totals.len());
    for (item_id, (score, _)) in totals {
        let rounded = score.round().clamp(0.0, f64::from(u32::MAX)) as u32;
        if rounded > 0 {
            counts.insert(item_id.to_owned(), rounded);
        }
    }
    counts
}

pub(super) fn compute_top_item_ids(
    rows: &[FrecencyEntry],
    limit: usize,
    now_ms: i64,
) -> Vec<String> {
    if limit == 0 || rows.is_empty() {
        return Vec::new();
    }
    let mut ranked: Vec<(&str, f64, i64)> = aggregated_scores(rows, now_ms)
        .into_iter()
        .filter(|(_, (score, _))| *score >= 0.05)
        .map(|(id, (score, last_ms))| (id, score, last_ms))
        .collect();
    ranked.sort_by(|left, right| {
        right
            .1
            .total_cmp(&left.1)
            .then_with(|| right.2.cmp(&left.2))
            .then_with(|| left.0.cmp(right.0))
    });
    ranked.truncate(limit);
    ranked.into_iter().map(|(id, _, _)| id.to_owned()).collect()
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

pub(super) fn now_unix_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|dur| i64::try_from(dur.as_millis()).ok())
        .unwrap_or(0)
}

pub(super) fn init_schema(conn: &Connection, wal: bool) -> anyhow::Result<()> {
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

pub(super) fn load_all_rows(conn: &Connection) -> anyhow::Result<Vec<FrecencyEntry>> {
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
    let mut rows = Vec::new();
    for row in iter {
        rows.push(row.context("failed to decode frecency row")?);
    }
    Ok(rows)
}

pub(super) fn persist_activation(
    conn: &mut Connection,
    entry: &FrecencyEntry,
) -> anyhow::Result<()> {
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
