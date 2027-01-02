//! Hardened read-only SQLite browser history readers (Chromium, Safari, Firefox)
//! with private temp snapshots, symlink rejection, URL scheme safety, and WAL-aware caching.

use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use spark_plugin_sdk::browser_config::EnabledBrowsers;

use crate::fs_guard::{SqliteStamp, StampedCache, probe_sqlite_stamp};
use crate::parse::{sanitize_http_url, sanitize_single_line_title};
use crate::profiles::{
    BrowserProfileKind, DiscoveredProfile, HostPlatform, discover_browser_profiles,
    discover_browser_profiles_in,
};
use crate::sqlite_snapshot::{SqlCell, SqlRunner, query_browser_sqlite_snapshot};

pub const MAX_HISTORY_ROWS_PER_DB: usize = 500;
pub const MAX_TOTAL_HISTORY_ROWS: usize = 3_000;

const CHROME_EPOCH_OFFSET_US: i64 = 11_644_473_600_000_000;
/// CoreData / Apple Cocoa reference date (`2001-01-01T00:00:00Z`) in Unix seconds.
const SAFARI_EPOCH_OFFSET_SECS: f64 = 978_307_200.0;
const HISTORY_CACHE_TTL: Duration = Duration::from_secs(2);
const HISTORY_CACHE_ENTRIES: usize = 32;

const CHROMIUM_SQL_HIDDEN: &str = "\
SELECT url, IFNULL(title, ''), IFNULL(visit_count, 0), IFNULL(last_visit_time, 0) \
FROM urls WHERE IFNULL(url, '') != '' AND IFNULL(hidden, 0) = 0 \
ORDER BY last_visit_time DESC LIMIT ?1";

const CHROMIUM_SQL_FALLBACK: &str = "\
SELECT url, IFNULL(title, ''), IFNULL(visit_count, 0), IFNULL(last_visit_time, 0) \
FROM urls WHERE IFNULL(url, '') != '' \
ORDER BY last_visit_time DESC LIMIT ?1";

const SAFARI_SQL_TITLE: &str = "\
SELECT hi.url, COALESCE(NULLIF(hv.title, ''), hi.url), COALESCE(hi.visit_count, 1), MAX(hv.visit_time) \
FROM history_visits hv JOIN history_items hi ON hi.id = hv.history_item \
WHERE IFNULL(hi.url, '') != '' \
GROUP BY hi.id ORDER BY MAX(hv.visit_time) DESC LIMIT ?1";

const SAFARI_SQL_FALLBACK: &str = "\
SELECT hi.url, hi.url, COALESCE(hi.visit_count, 1), MAX(hv.visit_time) \
FROM history_visits hv JOIN history_items hi ON hi.id = hv.history_item \
WHERE IFNULL(hi.url, '') != '' \
GROUP BY hi.id ORDER BY MAX(hv.visit_time) DESC LIMIT ?1";

const FIREFOX_SQL: &str = "\
SELECT url, IFNULL(title, ''), IFNULL(visit_count, 0), IFNULL(last_visit_date, 0) \
FROM moz_places WHERE IFNULL(visit_count, 0) > 0 AND IFNULL(url, '') != '' AND url NOT LIKE 'place:%' \
ORDER BY last_visit_date DESC LIMIT ?1";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BrowserHistoryEntry {
    pub browser_id: String,
    pub browser_name: String,
    pub profile: String,
    pub title: String,
    pub url: String,
    pub visit_count: i64,
    pub last_visit_unix_us: i64,
}

#[derive(Debug, Clone, Copy)]
enum StampEpoch {
    Chromium,
    Safari,
    Firefox,
}

fn history_cache() -> &'static StampedCache<PathBuf, SqliteStamp, Arc<[BrowserHistoryEntry]>> {
    static CACHE: OnceLock<StampedCache<PathBuf, SqliteStamp, Arc<[BrowserHistoryEntry]>>> =
        OnceLock::new();
    CACHE.get_or_init(|| StampedCache::new(HISTORY_CACHE_ENTRIES, HISTORY_CACHE_TTL))
}

pub fn read_chromium_history_sqlite(
    db_path: &Path,
    browser_id: &str,
    browser_name: &str,
    profile: &str,
    max_rows: usize,
) -> anyhow::Result<Vec<BrowserHistoryEntry>> {
    read_history_db(
        db_path,
        browser_id,
        browser_name,
        profile,
        max_rows,
        CHROMIUM_SQL_HIDDEN,
        Some(CHROMIUM_SQL_FALLBACK),
        StampEpoch::Chromium,
    )
}

pub fn read_safari_history_sqlite(
    db_path: &Path,
    max_rows: usize,
) -> anyhow::Result<Vec<BrowserHistoryEntry>> {
    read_history_db(
        db_path,
        "safari",
        "Safari",
        "Default",
        max_rows,
        SAFARI_SQL_TITLE,
        Some(SAFARI_SQL_FALLBACK),
        StampEpoch::Safari,
    )
}

pub fn read_firefox_history_sqlite(
    db_path: &Path,
    profile: &str,
    max_rows: usize,
) -> anyhow::Result<Vec<BrowserHistoryEntry>> {
    read_history_db(
        db_path,
        "firefox",
        "Firefox",
        profile,
        max_rows,
        FIREFOX_SQL,
        None,
        StampEpoch::Firefox,
    )
}

#[allow(clippy::too_many_arguments)]
fn read_history_db(
    db_path: &Path,
    browser_id: &str,
    browser_name: &str,
    profile: &str,
    max_rows: usize,
    primary_sql: &str,
    fallback_sql: Option<&str>,
    epoch: StampEpoch,
) -> anyhow::Result<Vec<BrowserHistoryEntry>> {
    let cap = max_rows.min(MAX_HISTORY_ROWS_PER_DB);
    if cap == 0 {
        return Ok(Vec::new());
    }
    let pre_stamp = probe_sqlite_stamp(db_path)?;
    if let Some(cached) = history_cache().get(&db_path.to_path_buf(), pre_stamp) {
        return Ok(cached.iter().take(cap).cloned().collect());
    }
    let clean_profile = sanitize_single_line_title(profile);
    let mut actual_stamp = pre_stamp;
    let entries =
        query_browser_sqlite_snapshot(db_path, Some(&mut actual_stamp), |run| match collect_rows(
            run,
            primary_sql,
            browser_id,
            browser_name,
            &clean_profile,
            epoch,
        ) {
            Ok(rows) => Ok(rows),
            Err(primary_err) => {
                let Some(alt) = fallback_sql else {
                    return Err(primary_err);
                };
                collect_rows(run, alt, browser_id, browser_name, &clean_profile, epoch)
            }
        })?;
    let shared: Arc<[BrowserHistoryEntry]> = Arc::from(entries.as_slice());
    history_cache().insert(db_path.to_path_buf(), actual_stamp, shared);
    Ok(entries.into_iter().take(cap).collect())
}

fn collect_rows(
    run: &mut SqlRunner<'_>,
    sql: &str,
    browser_id: &str,
    browser_name: &str,
    profile: &str,
    epoch: StampEpoch,
) -> anyhow::Result<Vec<BrowserHistoryEntry>> {
    let mut out = Vec::new();
    run(sql, MAX_HISTORY_ROWS_PER_DB, &mut |cells| {
        if out.len() >= MAX_HISTORY_ROWS_PER_DB {
            return false;
        }
        let Some(url) = cells.first().and_then(|c| sanitize_http_url(c.as_str())) else {
            return true;
        };
        let title = cells
            .get(1)
            .map(|c| sanitize_single_line_title(c.as_str()))
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| url.to_owned());
        let visit_count = cells.get(2).map_or(0, |c| c.as_i64().max(0));
        let last_visit_unix_us = cells
            .get(3)
            .map_or(0, |cell| normalize_timestamp_us(cell, epoch));
        out.push(BrowserHistoryEntry {
            browser_id: browser_id.to_owned(),
            browser_name: browser_name.to_owned(),
            profile: profile.to_owned(),
            title,
            url: url.to_owned(),
            visit_count,
            last_visit_unix_us,
        });
        true
    })?;
    Ok(out)
}

fn normalize_timestamp_us(cell: &SqlCell, epoch: StampEpoch) -> i64 {
    match epoch {
        StampEpoch::Chromium => {
            let raw = cell.as_i64();
            if raw <= CHROME_EPOCH_OFFSET_US {
                0
            } else {
                raw.saturating_sub(CHROME_EPOCH_OFFSET_US)
            }
        }
        StampEpoch::Safari => {
            let Some(secs) = cell.as_f64() else {
                return 0;
            };
            let unix_secs = secs + SAFARI_EPOCH_OFFSET_SECS;
            if !unix_secs.is_finite() || unix_secs <= 0.0 {
                return 0;
            }
            let micros = unix_secs * 1_000_000.0;
            if micros >= i64::MAX as f64 {
                i64::MAX
            } else {
                micros.round() as i64
            }
        }
        StampEpoch::Firefox => cell.as_i64().max(0),
    }
}

/// Collects recent browser history across all discovered real profiles under `home_dir`.
pub fn collect_browser_history_in(
    home_dir: &Path,
    platform: HostPlatform,
    enabled: EnabledBrowsers,
    max_total: usize,
) -> Vec<BrowserHistoryEntry> {
    let profiles = discover_browser_profiles_in(home_dir, platform, enabled);
    collect_from_profiles(&profiles, max_total)
}

/// Collects recent browser history across all enabled browser profiles for the active host user.
pub fn collect_browser_history(
    enabled: EnabledBrowsers,
    max_total: usize,
) -> Vec<BrowserHistoryEntry> {
    let profiles = discover_browser_profiles(enabled);
    collect_from_profiles(&profiles, max_total)
}

fn collect_from_profiles(
    profiles: &[DiscoveredProfile],
    max_total: usize,
) -> Vec<BrowserHistoryEntry> {
    let total_cap = max_total.min(MAX_TOTAL_HISTORY_ROWS);
    let mut out = Vec::new();
    for prof in profiles {
        if out.len() >= total_cap {
            break;
        }
        let rem = total_cap - out.len();
        let Some(db_path) = prof.history_db_path.as_deref() else {
            continue;
        };
        let rows = match prof.kind {
            BrowserProfileKind::Chromium => read_chromium_history_sqlite(
                db_path,
                &prof.browser_id,
                &prof.browser_name,
                &prof.profile_name,
                rem.min(MAX_HISTORY_ROWS_PER_DB),
            )
            .unwrap_or_default(),
            BrowserProfileKind::Safari => {
                read_safari_history_sqlite(db_path, rem.min(MAX_HISTORY_ROWS_PER_DB))
                    .unwrap_or_default()
            }
            BrowserProfileKind::Firefox => read_firefox_history_sqlite(
                db_path,
                &prof.profile_name,
                rem.min(MAX_HISTORY_ROWS_PER_DB),
            )
            .unwrap_or_default(),
        };
        out.extend(rows);
    }
    out.sort_by(|a, b| {
        b.last_visit_unix_us
            .cmp(&a.last_visit_unix_us)
            .then_with(|| b.visit_count.cmp(&a.visit_count))
            .then_with(|| a.url.cmp(&b.url))
    });
    if out.len() > total_cap {
        out.truncate(total_cap);
    }
    out
}
