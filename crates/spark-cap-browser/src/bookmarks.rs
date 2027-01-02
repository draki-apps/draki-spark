//! Hardened browser bookmarks readers (Chromium JSON & Firefox SQLite) with symlink checks,
//! bounded folder depth & item counts, HTTP/HTTPS URL filtering, and poison-safe mtime/TTL caching.

use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use anyhow::Context;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use spark_plugin_sdk::browser_config::EnabledBrowsers;

use crate::fs_guard::{
    FileStamp, SqliteStamp, StampedCache, probe_sqlite_stamp, read_regular_file_capped,
    real_regular_file_meta,
};
use crate::parse::{sanitize_http_url, sanitize_single_line_title};
use crate::profiles::{
    BrowserProfileKind, HostPlatform, discover_browser_profiles, discover_browser_profiles_in,
};
use crate::sqlite_snapshot::query_browser_sqlite_snapshot;

pub const MAX_BOOKMARKS_JSON_BYTES: u64 = 16 * 1024 * 1024;
pub const MAX_BOOKMARK_FOLDER_DEPTH: usize = 32;
pub const MAX_BOOKMARKS_PER_PROFILE: usize = 4_000;
pub const MAX_TOTAL_BOOKMARKS: usize = 8_000;

const CHROME_EPOCH_OFFSET_US: i64 = 11_644_473_600_000_000;
const UTF8_BOM: &[u8; 3] = &[0xEF, 0xBB, 0xBF];
const BOOKMARKS_CACHE_TTL: Duration = Duration::from_secs(2);
const BOOKMARKS_CACHE_ENTRIES: usize = 32;

const FIREFOX_BOOKMARKS_SQL: &str = "\
SELECT IFNULL(b.title, ''), IFNULL(p.url, ''), IFNULL(parent.title, ''), IFNULL(b.lastModified, 0) \
FROM moz_bookmarks b \
JOIN moz_places p ON p.id = b.fk \
LEFT JOIN moz_bookmarks parent ON parent.id = b.parent \
WHERE b.type = 1 AND IFNULL(p.url, '') NOT LIKE 'place:%' \
LIMIT ?1";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BrowserBookmark {
    pub browser_id: String,
    pub browser_name: String,
    pub profile: String,
    pub title: String,
    pub url: String,
    pub folder: String,
    pub last_used_unix_us: i64,
}

fn json_cache() -> &'static StampedCache<PathBuf, FileStamp, Arc<[BrowserBookmark]>> {
    static CACHE: OnceLock<StampedCache<PathBuf, FileStamp, Arc<[BrowserBookmark]>>> =
        OnceLock::new();
    CACHE.get_or_init(|| StampedCache::new(BOOKMARKS_CACHE_ENTRIES, BOOKMARKS_CACHE_TTL))
}

fn sqlite_cache() -> &'static StampedCache<PathBuf, SqliteStamp, Arc<[BrowserBookmark]>> {
    static CACHE: OnceLock<StampedCache<PathBuf, SqliteStamp, Arc<[BrowserBookmark]>>> =
        OnceLock::new();
    CACHE.get_or_init(|| StampedCache::new(BOOKMARKS_CACHE_ENTRIES, BOOKMARKS_CACHE_TTL))
}

/// Parses a Chromium-family `Bookmarks` JSON payload with depth, count, and URL scheme bounds.
pub fn parse_chromium_bookmarks_json(
    raw_bytes: &[u8],
    browser_id: &str,
    browser_name: &str,
    profile: &str,
    max_items: usize,
) -> anyhow::Result<Vec<BrowserBookmark>> {
    if raw_bytes.len() as u64 > MAX_BOOKMARKS_JSON_BYTES {
        anyhow::bail!(
            "bookmarks JSON exceeds {} byte cap",
            MAX_BOOKMARKS_JSON_BYTES
        );
    }
    let body = raw_bytes.strip_prefix(UTF8_BOM).unwrap_or(raw_bytes);
    let root_val: Value = serde_json::from_slice(body).context("parse Chromium Bookmarks JSON")?;
    let cap = max_items.min(MAX_BOOKMARKS_PER_PROFILE);
    if cap == 0 {
        return Ok(Vec::new());
    }
    let Some(roots) = root_val.get("roots").and_then(Value::as_object) else {
        anyhow::bail!("Chromium Bookmarks JSON is missing `roots` object");
    };
    let clean_profile = sanitize_single_line_title(profile);
    let mut keys: Vec<&String> = roots.keys().collect();
    keys.sort_unstable();
    let mut out = Vec::new();
    for key in keys {
        if out.len() >= cap {
            break;
        }
        if let Some(node) = roots.get(key) {
            walk_chromium_node(
                node,
                "",
                browser_id,
                browser_name,
                &clean_profile,
                0,
                cap,
                &mut out,
            );
        }
    }
    Ok(out)
}

#[allow(clippy::too_many_arguments)]
fn walk_chromium_node(
    node: &Value,
    folder: &str,
    browser_id: &str,
    browser_name: &str,
    profile: &str,
    depth: usize,
    cap: usize,
    out: &mut Vec<BrowserBookmark>,
) {
    if depth > MAX_BOOKMARK_FOLDER_DEPTH || out.len() >= cap {
        return;
    }
    let Some(obj) = node.as_object() else {
        return;
    };
    let raw_name = obj.get("name").and_then(Value::as_str).unwrap_or("");
    let name = sanitize_single_line_title(raw_name);
    let kind = obj.get("type").and_then(Value::as_str).unwrap_or("");

    if kind == "url" {
        let Some(url) = obj
            .get("url")
            .and_then(Value::as_str)
            .and_then(sanitize_http_url)
        else {
            return;
        };
        let last_used_unix_us = chromium_time_to_unix_us(obj, "date_last_used")
            .max(chromium_time_to_unix_us(obj, "date_added"));
        out.push(BrowserBookmark {
            browser_id: browser_id.to_owned(),
            browser_name: browser_name.to_owned(),
            profile: profile.to_owned(),
            title: if name.is_empty() {
                url.to_owned()
            } else {
                name
            },
            url: url.to_owned(),
            folder: folder.to_owned(),
            last_used_unix_us,
        });
        return;
    }

    if depth == MAX_BOOKMARK_FOLDER_DEPTH {
        return;
    }
    let Some(children) = obj.get("children").and_then(Value::as_array) else {
        return;
    };
    let next_folder = if folder.is_empty() {
        name
    } else if name.is_empty() {
        folder.to_owned()
    } else {
        sanitize_single_line_title(&format!("{folder} / {name}"))
    };
    for child in children {
        if out.len() >= cap {
            break;
        }
        walk_chromium_node(
            child,
            &next_folder,
            browser_id,
            browser_name,
            profile,
            depth + 1,
            cap,
            out,
        );
    }
}

fn chromium_time_to_unix_us(obj: &serde_json::Map<String, Value>, field: &str) -> i64 {
    let raw = match obj.get(field) {
        Some(Value::String(s)) => s.trim().parse::<i64>().unwrap_or(0),
        Some(Value::Number(n)) => n.as_i64().unwrap_or(0),
        _ => 0,
    };
    if raw <= CHROME_EPOCH_OFFSET_US {
        0
    } else {
        raw.saturating_sub(CHROME_EPOCH_OFFSET_US)
    }
}

/// Reads and caches a Chromium `Bookmarks` file (rejecting symlinks and oversized payloads).
pub fn read_chromium_bookmarks_file(
    path: &Path,
    browser_id: &str,
    browser_name: &str,
    profile: &str,
    max_items: usize,
) -> anyhow::Result<Vec<BrowserBookmark>> {
    let cap = max_items.min(MAX_BOOKMARKS_PER_PROFILE);
    if cap == 0 {
        return Ok(Vec::new());
    }
    let meta = real_regular_file_meta(path)
        .ok_or_else(|| anyhow::anyhow!("bookmarks path is missing, non-regular, or symlinked"))?;
    if meta.len() > MAX_BOOKMARKS_JSON_BYTES {
        anyhow::bail!(
            "bookmarks file exceeds {} byte cap",
            MAX_BOOKMARKS_JSON_BYTES
        );
    }
    let pre_stamp = FileStamp::from_meta(&meta);
    if let Some(cached) = json_cache().get(&path.to_path_buf(), pre_stamp) {
        return Ok(cached.iter().take(cap).cloned().collect());
    }
    let (bytes, stamp) = read_regular_file_capped(path, MAX_BOOKMARKS_JSON_BYTES)?;
    let parsed = parse_chromium_bookmarks_json(
        &bytes,
        browser_id,
        browser_name,
        profile,
        MAX_BOOKMARKS_PER_PROFILE,
    )?;
    let shared: Arc<[BrowserBookmark]> = Arc::from(parsed.as_slice());
    json_cache().insert(path.to_path_buf(), stamp, shared);
    Ok(parsed.into_iter().take(cap).collect())
}

/// Reads and caches Firefox bookmarks from a `places.sqlite` snapshot without locking the live DB.
pub fn read_firefox_bookmarks_sqlite(
    db_path: &Path,
    profile: &str,
    max_items: usize,
) -> anyhow::Result<Vec<BrowserBookmark>> {
    let cap = max_items.min(MAX_BOOKMARKS_PER_PROFILE);
    if cap == 0 {
        return Ok(Vec::new());
    }
    let pre_stamp = probe_sqlite_stamp(db_path)?;
    if let Some(cached) = sqlite_cache().get(&db_path.to_path_buf(), pre_stamp) {
        return Ok(cached.iter().take(cap).cloned().collect());
    }
    let clean_profile = sanitize_single_line_title(profile);
    let mut actual_stamp = pre_stamp;
    let parsed = query_browser_sqlite_snapshot(db_path, Some(&mut actual_stamp), |run| {
        let mut items = Vec::new();
        run(
            FIREFOX_BOOKMARKS_SQL,
            MAX_BOOKMARKS_PER_PROFILE,
            &mut |cells| {
                if items.len() >= MAX_BOOKMARKS_PER_PROFILE {
                    return false;
                }
                let Some(url) = cells.get(1).and_then(|c| sanitize_http_url(c.as_str())) else {
                    return true;
                };
                let title = cells
                    .first()
                    .map(|c| sanitize_single_line_title(c.as_str()))
                    .filter(|t| !t.is_empty())
                    .unwrap_or_else(|| url.to_owned());
                let folder = cells
                    .get(2)
                    .map(|c| sanitize_single_line_title(c.as_str()))
                    .unwrap_or_default();
                let modified_us = cells.get(3).map_or(0, |c| c.as_i64().max(0));
                items.push(BrowserBookmark {
                    browser_id: "firefox".to_owned(),
                    browser_name: "Firefox".to_owned(),
                    profile: clean_profile.clone(),
                    title,
                    url: url.to_owned(),
                    folder,
                    last_used_unix_us: modified_us,
                });
                true
            },
        )?;
        Ok(items)
    })?;
    let shared: Arc<[BrowserBookmark]> = Arc::from(parsed.as_slice());
    sqlite_cache().insert(db_path.to_path_buf(), actual_stamp, shared);
    Ok(parsed.into_iter().take(cap).collect())
}

/// Collects bookmarks across all discovered real profiles under `home_dir`.
pub fn collect_browser_bookmarks_in(
    home_dir: &Path,
    platform: HostPlatform,
    enabled: EnabledBrowsers,
    max_total: usize,
) -> Vec<BrowserBookmark> {
    let profiles = discover_browser_profiles_in(home_dir, platform, enabled);
    collect_from_profiles(&profiles, max_total)
}

/// Collects bookmarks across all enabled browser profiles for the active host user.
pub fn collect_browser_bookmarks(
    enabled: EnabledBrowsers,
    max_total: usize,
) -> Vec<BrowserBookmark> {
    let profiles = discover_browser_profiles(enabled);
    collect_from_profiles(&profiles, max_total)
}

fn collect_from_profiles(
    profiles: &[crate::profiles::DiscoveredProfile],
    max_total: usize,
) -> Vec<BrowserBookmark> {
    let total_cap = max_total.min(MAX_TOTAL_BOOKMARKS);
    let mut out = Vec::new();
    for prof in profiles {
        if out.len() >= total_cap {
            break;
        }
        let rem = total_cap - out.len();
        let Some(path) = prof.bookmarks_path.as_deref() else {
            continue;
        };
        let found = match prof.kind {
            BrowserProfileKind::Chromium => read_chromium_bookmarks_file(
                path,
                &prof.browser_id,
                &prof.browser_name,
                &prof.profile_name,
                rem,
            )
            .unwrap_or_default(),
            BrowserProfileKind::Firefox => {
                read_firefox_bookmarks_sqlite(path, &prof.profile_name, rem).unwrap_or_default()
            }
            BrowserProfileKind::Safari => Vec::new(),
        };
        out.extend(found);
    }
    out
}
