//! Read-only browser history search across Chromium, Safari, and Firefox.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use spark_core::{ItemAction, ItemKind, QueryContext, SearchItem};
use tokio_util::sync::CancellationToken;

use crate::browser_config::{self, BrowserSourceStore, ChromiumInstall, EnabledBrowsers};
use crate::util::{self, BuiltinPlugin, ItemDraft};

pub(crate) const META: util::PluginMeta = util::PluginMeta {
    id: "browser-history",
    name: "Browser History",
    description: "Search Chrome, Arc, Brave, Edge, Vivaldi, Safari, and Firefox history",
    trigger: "bh",
    icon_key: "globe",
    accent_hex: "#64D2FF",
    category: "Web",
    placeholder: "Search browser history",
    debounce_ms: 60,
};

const CACHE_TTL: Duration = Duration::from_secs(45);
pub(crate) const PER_PROFILE_LIMIT: usize = 300;
pub(crate) const TOTAL_LIMIT: usize = 800;

#[derive(Debug, Clone, PartialEq, Eq)]
struct HistoryEntry {
    browser: String,
    profile: String,
    title: String,
    url: String,
    visit_count: i64,
    last_visit_unix_us: i64,
}

#[derive(Clone)]
struct HistorySnapshot {
    generation: u64,
    entries: Vec<HistoryEntry>,
}

#[derive(Debug, Clone)]
pub(crate) struct HistoryRoots {
    pub chromium: Vec<ChromiumInstall>,
    pub safari_history: Option<PathBuf>,
    pub firefox_profiles: Option<PathBuf>,
}

#[derive(Clone)]
pub(crate) struct BrowserHistoryPlugin {
    cache: Arc<util::Cache<HistorySnapshot>>,
    sources: Arc<BrowserSourceStore>,
    roots: HistoryRoots,
}

impl BrowserHistoryPlugin {
    pub(crate) fn new(sources: Arc<BrowserSourceStore>) -> Arc<Self> {
        Self::with_roots(sources, system_roots())
    }

    pub(crate) fn with_roots(sources: Arc<BrowserSourceStore>, roots: HistoryRoots) -> Arc<Self> {
        let plugin = Arc::new(Self {
            cache: Arc::new(util::Cache::new(CACHE_TTL)),
            sources: Arc::clone(&sources),
            roots,
        });
        let cache = Arc::clone(&plugin.cache);
        sources.subscribe(Arc::new(move || cache.clear()));
        plugin
    }

    pub(crate) async fn run_query(
        &self,
        ctx: &QueryContext,
        cancel: &CancellationToken,
    ) -> Vec<SearchItem> {
        if cancel.is_cancelled() {
            return Vec::new();
        }
        let query = util::search_text(ctx).to_owned();
        for _ in 0..3 {
            if cancel.is_cancelled() {
                return Vec::new();
            }
            let enabled = self.sources.snapshot();
            if let Some(cached) = self.cache.get()
                && cached.generation == enabled.generation
            {
                return items_from_history(&cached.entries, &query);
            }
            let roots = self.roots.clone();
            let cancel_for_load = cancel.clone();
            let loaded = util::blocking(cancel, move || {
                collect_history(&roots, enabled, &cancel_for_load)
            })
            .await
            .unwrap_or_default();
            if cancel.is_cancelled() {
                return Vec::new();
            }
            if self.sources.snapshot().generation == enabled.generation {
                self.cache.set(HistorySnapshot {
                    generation: enabled.generation,
                    entries: loaded.clone(),
                });
                return items_from_history(&loaded, &query);
            }
        }
        Vec::new()
    }

    #[cfg(test)]
    pub(crate) fn prime_cache_for_test(&self) {
        self.cache.set(HistorySnapshot {
            generation: self.sources.snapshot().generation,
            entries: vec![HistoryEntry {
                browser: "Chrome".to_owned(),
                profile: "Default".to_owned(),
                title: "Cached".to_owned(),
                url: "https://cached.example".to_owned(),
                visit_count: 1,
                last_visit_unix_us: 1,
            }],
        });
    }

    #[cfg(test)]
    pub(crate) fn cache_is_primed(&self) -> bool {
        self.cache.get().is_some()
    }
}

impl BuiltinPlugin for BrowserHistoryPlugin {
    fn meta(&self) -> &'static util::PluginMeta {
        &META
    }

    fn query<'a>(
        &'a self,
        ctx: &'a QueryContext,
        cancel: &'a CancellationToken,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Vec<SearchItem>> + Send + 'a>> {
        util::box_future(self.run_query(ctx, cancel))
    }

    fn execute<'a>(
        &'a self,
        action_id: &'a str,
        _payload: &'a str,
        _cancel: &'a CancellationToken,
    ) -> std::pin::Pin<
        Box<
            dyn std::future::Future<Output = anyhow::Result<spark_core::PluginActionOutcome>>
                + Send
                + 'a,
        >,
    > {
        let action_id = action_id.to_owned();
        util::box_future(async move {
            anyhow::bail!("unsupported browser history action `{action_id}`")
        })
    }
}

fn system_roots() -> HistoryRoots {
    HistoryRoots {
        chromium: browser_config::chromium_installs(),
        safari_history: browser_config::safari_history_path(),
        firefox_profiles: browser_config::firefox_profiles_dir(),
    }
}

fn collect_history(
    roots: &HistoryRoots,
    enabled: EnabledBrowsers,
    cancel: &CancellationToken,
) -> Vec<HistoryEntry> {
    if cancel.is_cancelled() {
        return Vec::new();
    }
    let mut entries = Vec::new();
    for install in &roots.chromium {
        if cancel.is_cancelled() {
            return Vec::new();
        }
        if !enabled.allows(install.id) {
            continue;
        }
        entries.extend(read_chromium_tree(&install.user_data_dir, install.name));
    }
    if enabled.allows("safari")
        && !cancel.is_cancelled()
        && let Some(path) = &roots.safari_history
    {
        entries.extend(read_safari_history(path).unwrap_or_default());
    }
    if enabled.allows("firefox")
        && !cancel.is_cancelled()
        && let Some(dir) = &roots.firefox_profiles
    {
        for places in firefox_places_in(dir) {
            if cancel.is_cancelled() {
                return Vec::new();
            }
            entries.extend(read_firefox_history(&places).unwrap_or_default());
        }
    }
    if cancel.is_cancelled() {
        return Vec::new();
    }
    cap_history(entries)
}

fn read_chromium_tree(user_data_dir: &Path, browser: &str) -> Vec<HistoryEntry> {
    let Ok(entries) = std::fs::read_dir(user_data_dir) else {
        return Vec::new();
    };
    let mut history = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name != "Default" && !name.starts_with("Profile ") {
            continue;
        }
        let file = entry.path().join("History");
        if !file.is_file() {
            continue;
        }
        history.extend(read_chromium_history(&file, browser, &name).unwrap_or_default());
    }
    history
}

fn read_chromium_history(
    path: &Path,
    browser: &str,
    profile: &str,
) -> anyhow::Result<Vec<HistoryEntry>> {
    let browser = browser.to_owned();
    let profile = profile.to_owned();
    crate::sqlite_io::with_sqlite_readonly(path, "spark-history", move |connection| {
        query_chromium(connection, &browser, &profile)
    })
}

fn query_chromium(
    connection: &rusqlite::Connection,
    browser: &str,
    profile: &str,
) -> anyhow::Result<Vec<HistoryEntry>> {
    let with_hidden =
        "SELECT url, IFNULL(title, ''), IFNULL(visit_count, 0), IFNULL(last_visit_time, 0)
         FROM urls
         WHERE IFNULL(url, '') != ''
           AND IFNULL(hidden, 0) = 0
         ORDER BY last_visit_time DESC
         LIMIT ?1";
    let without_hidden =
        "SELECT url, IFNULL(title, ''), IFNULL(visit_count, 0), IFNULL(last_visit_time, 0)
         FROM urls
         WHERE IFNULL(url, '') != ''
         ORDER BY last_visit_time DESC
         LIMIT ?1";
    match query_chromium_sql(connection, with_hidden, browser, profile) {
        Ok(entries) => Ok(entries),
        Err(_) => query_chromium_sql(connection, without_hidden, browser, profile),
    }
}

fn query_chromium_sql(
    connection: &rusqlite::Connection,
    sql: &str,
    browser: &str,
    profile: &str,
) -> anyhow::Result<Vec<HistoryEntry>> {
    let mut statement = connection.prepare(sql)?;
    let rows = statement.query_map([PER_PROFILE_LIMIT as i64], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, i64>(2)?,
            row.get::<_, i64>(3)?,
        ))
    })?;
    let mut entries = Vec::new();
    for row in rows {
        let (url, title, visit_count, last_visit_time) = row?;
        if url.is_empty() {
            continue;
        }
        entries.push(HistoryEntry {
            browser: browser.to_owned(),
            profile: profile.to_owned(),
            title,
            url,
            visit_count: visit_count.max(0),
            last_visit_unix_us: chrome_to_unix_us(last_visit_time),
        });
    }
    Ok(entries)
}

fn read_safari_history(path: &Path) -> anyhow::Result<Vec<HistoryEntry>> {
    crate::sqlite_io::with_sqlite_readonly(path, "spark-history", |connection| {
        query_safari(connection)
    })
}

fn query_safari(connection: &rusqlite::Connection) -> anyhow::Result<Vec<HistoryEntry>> {
    let with_title = "SELECT hi.url,
            COALESCE(NULLIF(hv.title, ''), hi.url),
            COALESCE(hi.visit_count, 1),
            MAX(hv.visit_time)
         FROM history_visits hv
         JOIN history_items hi ON hi.id = hv.history_item
         WHERE IFNULL(hi.url, '') != ''
         GROUP BY hi.id
         ORDER BY MAX(hv.visit_time) DESC
         LIMIT ?1";
    let without_title = "SELECT hi.url,
            hi.url,
            COALESCE(hi.visit_count, 1),
            MAX(hv.visit_time)
         FROM history_visits hv
         JOIN history_items hi ON hi.id = hv.history_item
         WHERE IFNULL(hi.url, '') != ''
         GROUP BY hi.id
         ORDER BY MAX(hv.visit_time) DESC
         LIMIT ?1";
    match query_safari_sql(connection, with_title) {
        Ok(entries) => Ok(entries),
        Err(_) => query_safari_sql(connection, without_title),
    }
}

fn query_safari_sql(
    connection: &rusqlite::Connection,
    sql: &str,
) -> anyhow::Result<Vec<HistoryEntry>> {
    let mut statement = connection.prepare(sql)?;
    let rows = statement.query_map([PER_PROFILE_LIMIT as i64], |row| {
        let visit_time = row
            .get::<_, f64>(3)
            .or_else(|_| row.get::<_, i64>(3).map(|value| value as f64))?;
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, i64>(2)?,
            visit_time,
        ))
    })?;
    let mut entries = Vec::new();
    for row in rows {
        let (url, title, visit_count, visit_time) = row?;
        if url.is_empty() {
            continue;
        }
        entries.push(HistoryEntry {
            browser: "Safari".to_owned(),
            profile: "Default".to_owned(),
            title,
            url,
            visit_count: visit_count.max(0),
            last_visit_unix_us: safari_to_unix_us(visit_time),
        });
    }
    Ok(entries)
}

fn read_firefox_history(path: &Path) -> anyhow::Result<Vec<HistoryEntry>> {
    crate::sqlite_io::with_sqlite_readonly(path, "spark-history", |connection| {
        query_firefox(connection)
    })
}

fn query_firefox(connection: &rusqlite::Connection) -> anyhow::Result<Vec<HistoryEntry>> {
    let mut statement = connection.prepare(
        "SELECT url, IFNULL(title, ''), IFNULL(visit_count, 0), IFNULL(last_visit_date, 0)
         FROM moz_places
         WHERE IFNULL(visit_count, 0) > 0
           AND IFNULL(url, '') != ''
           AND url NOT LIKE 'place:%'
         ORDER BY last_visit_date DESC
         LIMIT ?1",
    )?;
    let rows = statement.query_map([PER_PROFILE_LIMIT as i64], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, i64>(2)?,
            row.get::<_, i64>(3)?,
        ))
    })?;
    let mut entries = Vec::new();
    for row in rows {
        let (url, title, visit_count, last_visit_date) = row?;
        entries.push(HistoryEntry {
            browser: "Firefox".to_owned(),
            profile: "Default".to_owned(),
            title,
            url,
            visit_count: visit_count.max(0),
            last_visit_unix_us: last_visit_date.max(0),
        });
    }
    Ok(entries)
}

fn firefox_places_in(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut files = Vec::new();
    for entry in entries.flatten() {
        let places = entry.path().join("places.sqlite");
        if places.is_file() {
            files.push(places);
        }
    }
    files
}

fn cap_history(entries: Vec<HistoryEntry>) -> Vec<HistoryEntry> {
    let mut index = HashMap::<String, usize>::new();
    let mut merged = Vec::new();
    for entry in entries {
        let key = format!("{}\n{}", entry.browser, entry.url);
        if let Some(slot) = index.get(&key).copied() {
            merge_entry(&mut merged[slot], entry);
        } else {
            index.insert(key, merged.len());
            merged.push(entry);
        }
    }
    merged.sort_by(|left, right| {
        right
            .last_visit_unix_us
            .cmp(&left.last_visit_unix_us)
            .then_with(|| left.url.cmp(&right.url))
    });
    merged.truncate(TOTAL_LIMIT);
    merged
}

fn merge_entry(existing: &mut HistoryEntry, entry: HistoryEntry) {
    if entry.last_visit_unix_us >= existing.last_visit_unix_us {
        existing.last_visit_unix_us = entry.last_visit_unix_us;
        existing.profile = entry.profile;
        if !entry.title.trim().is_empty() {
            existing.title = entry.title;
        }
    } else if existing.title.trim().is_empty() && !entry.title.trim().is_empty() {
        existing.title = entry.title;
    }
    existing.visit_count = existing.visit_count.max(entry.visit_count);
}

fn chrome_to_unix_us(chrome_us: i64) -> i64 {
    const OFFSET_US: i64 = 11_644_473_600_000_000;
    chrome_us.saturating_sub(OFFSET_US).max(0)
}

fn safari_to_unix_us(cf_absolute_seconds: f64) -> i64 {
    const OFFSET_SECS: f64 = 978_307_200.0;
    if !cf_absolute_seconds.is_finite() {
        return 0;
    }
    let unix_secs = cf_absolute_seconds + OFFSET_SECS;
    if unix_secs <= 0.0 {
        return 0;
    }
    (unix_secs * 1_000_000.0) as i64
}

fn items_from_history(entries: &[HistoryEntry], query: &str) -> Vec<SearchItem> {
    let mut scorer = util::Scorer::new(query);
    let mut items = Vec::new();
    for (index, entry) in entries.iter().enumerate() {
        let title = if entry.title.trim().is_empty() {
            entry.url.clone()
        } else {
            entry.title.clone()
        };
        let Some(match_score) = scorer.score(&[title.as_str(), entry.url.as_str()]) else {
            continue;
        };
        items.push(util::draft_item(ItemDraft {
            id: format!(
                "browser-history:{}:{}:{index}",
                entry.browser, entry.profile
            ),
            title,
            subtitle: entry.url.clone(),
            kind: ItemKind::Plugin,
            icon_key: "globe".to_owned(),
            path: None,
            preview_text: None,
            badge: Some(entry.browser.clone()),
            score: blended_score(match_score, entry.last_visit_unix_us, entry.visit_count),
            primary: ItemAction::OpenUrl {
                url: entry.url.clone(),
            },
            secondary: vec![util::named(
                "copy-url",
                "Copy URL",
                "⌘C",
                ItemAction::CopyText {
                    text: entry.url.clone(),
                },
            )],
        }));
    }
    util::sort_items(&mut items);
    items
}

fn blended_score(match_score: i64, last_visit_unix_us: i64, visit_count: i64) -> i64 {
    let recency_secs = last_visit_unix_us.saturating_div(1_000_000).max(0);
    let visits = visit_count.clamp(0, 999);
    match_score
        .saturating_mul(10_000_000_000_000)
        .saturating_add(recency_secs.saturating_mul(1_000))
        .saturating_add(visits)
}

#[cfg(test)]
mod tests {
    use super::*;
    use spark_core::ItemAction;

    fn ctx(terms: &str) -> QueryContext {
        QueryContext {
            generation: 1,
            raw_query: if terms.is_empty() {
                "bh".to_owned()
            } else {
                format!("bh {terms}")
            },
            trigger: Some("bh".to_owned()),
            terms: terms.to_owned(),
            limit: 50,
        }
    }

    fn write_chromium_history(path: &Path, rows: &[(i64, &str, &str, i64)]) {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        let connection = rusqlite::Connection::open(path).unwrap();
        connection
            .execute_batch(
                "CREATE TABLE urls (
                    id INTEGER PRIMARY KEY,
                    url LONGVARCHAR,
                    title LONGVARCHAR,
                    visit_count INTEGER DEFAULT 0 NOT NULL,
                    typed_count INTEGER DEFAULT 0 NOT NULL,
                    last_visit_time INTEGER NOT NULL,
                    hidden INTEGER DEFAULT 0 NOT NULL
                );",
            )
            .unwrap();
        for (index, (hidden, url, title, last_visit)) in rows.iter().enumerate() {
            connection
                .execute(
                    "INSERT INTO urls (id, url, title, visit_count, last_visit_time, hidden) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                    rusqlite::params![index as i64 + 1, url, title, index as i64 + 1, last_visit, hidden],
                )
                .unwrap();
        }
    }

    #[test]
    fn meta_matches_the_history_contract() {
        assert_eq!(META.id, "browser-history");
        assert_eq!(META.name, "Browser History");
        assert_eq!(META.trigger, "bh");
        assert_eq!(META.icon_key, "globe");
        assert_eq!(META.category, "Web");
        assert_eq!(META.debounce_ms, 60);
        assert_eq!(META.placeholder, "Search browser history");
        assert!(CACHE_TTL >= Duration::from_secs(30) && CACHE_TTL <= Duration::from_secs(60));
    }

    #[test]
    fn epoch_conversions_land_on_unix_microseconds() {
        assert_eq!(
            chrome_to_unix_us(13_344_473_600_000_000),
            1_700_000_000_000_000
        );
        assert_eq!(safari_to_unix_us(721_692_800.0), 1_700_000_000_000_000);
        assert_eq!(chrome_to_unix_us(0), 0);
        assert_eq!(safari_to_unix_us(-978_307_200.0), 0);
    }

    #[test]
    fn ranking_prefers_the_match_then_recency_then_visits() {
        let entries = vec![
            HistoryEntry {
                browser: "Chrome".to_owned(),
                profile: "Default".to_owned(),
                title: "Rust".to_owned(),
                url: "https://www.rust-lang.org".to_owned(),
                visit_count: 2,
                last_visit_unix_us: 1_000_000_000,
            },
            HistoryEntry {
                browser: "Firefox".to_owned(),
                profile: "Default".to_owned(),
                title: "Rust Book".to_owned(),
                url: "https://doc.rust-lang.org".to_owned(),
                visit_count: 9,
                last_visit_unix_us: 5_000_000_000,
            },
            HistoryEntry {
                browser: "Safari".to_owned(),
                profile: "Default".to_owned(),
                title: "Other".to_owned(),
                url: "https://example.com".to_owned(),
                visit_count: 40,
                last_visit_unix_us: 9_000_000_000,
            },
        ];
        let matched = items_from_history(&entries, "rust");
        assert_eq!(matched.len(), 2);
        assert_eq!(matched[0].title, "Rust Book");
        assert_eq!(matched[0].badge.as_deref(), Some("Firefox"));
        assert_eq!(matched[0].icon_key, "globe");
        assert_eq!(matched[0].subtitle, "https://doc.rust-lang.org");
        assert!(matches!(
            &matched[0].primary_action,
            ItemAction::OpenUrl { url } if url == "https://doc.rust-lang.org"
        ));
        assert_eq!(matched[0].secondary_actions[0].label, "Copy URL");
        assert!(matches!(
            &matched[0].secondary_actions[0].action,
            ItemAction::CopyText { text } if text == "https://doc.rust-lang.org"
        ));

        let recent = items_from_history(&entries, "");
        assert_eq!(recent[0].title, "Other");
        assert_eq!(recent[1].title, "Rust Book");
        assert_eq!(recent[2].title, "Rust");

        let tied = vec![
            HistoryEntry {
                browser: "Chrome".to_owned(),
                profile: "Default".to_owned(),
                title: "Low".to_owned(),
                url: "https://low.example".to_owned(),
                visit_count: 1,
                last_visit_unix_us: 4_000_000_000,
            },
            HistoryEntry {
                browser: "Chrome".to_owned(),
                profile: "Default".to_owned(),
                title: "High".to_owned(),
                url: "https://high.example".to_owned(),
                visit_count: 40,
                last_visit_unix_us: 4_000_000_000,
            },
        ];
        let ordered = items_from_history(&tied, "");
        assert_eq!(ordered[0].title, "High");
    }

    #[test]
    fn chromium_history_is_capped_and_readable_while_locked() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Default").join("History");
        let newest = 13_344_473_600_000_000_i64;
        let mut rows = Vec::new();
        rows.push((1_i64, "https://hidden.example", "Hidden", newest + 10));
        for index in 0..(PER_PROFILE_LIMIT + 15) {
            rows.push((
                0,
                Box::leak(format!("https://example.com/{index}").into_boxed_str()),
                Box::leak(format!("Page {index}").into_boxed_str()),
                newest - i64::try_from(index).unwrap(),
            ));
        }
        let borrowed: Vec<(i64, &str, &str, i64)> = rows
            .iter()
            .map(|(hidden, url, title, time)| (*hidden, *url, *title, *time))
            .collect();
        write_chromium_history(&path, &borrowed);
        let connection = rusqlite::Connection::open(&path).unwrap();
        connection.execute_batch("BEGIN EXCLUSIVE").unwrap();
        let entries = read_chromium_history(&path, "Chrome", "Default").unwrap();
        drop(connection);
        assert_eq!(entries.len(), PER_PROFILE_LIMIT);
        assert_eq!(entries[0].url, "https://example.com/0");
        assert_eq!(entries[0].title, "Page 0");
        assert_eq!(entries[0].browser, "Chrome");
        assert_eq!(entries[0].last_visit_unix_us, 1_700_000_000_000_000);
        assert!(
            entries
                .iter()
                .all(|entry| entry.url != "https://hidden.example")
        );
        assert!(entries.iter().all(|entry| entry.url != format!("https://example.com/{}", PER_PROFILE_LIMIT + 14)));
    }

    #[test]
    fn safari_history_uses_the_latest_visit_title() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("History.db");
        let connection = rusqlite::Connection::open(&path).unwrap();
        connection
            .execute_batch(
                "CREATE TABLE history_items (id INTEGER PRIMARY KEY, url TEXT, visit_count INTEGER);
                 CREATE TABLE history_visits (id INTEGER PRIMARY KEY, history_item INTEGER, visit_time REAL, title TEXT);
                 INSERT INTO history_items (id, url, visit_count) VALUES (1, 'https://apple.com', 2), (2, 'https://example.com', 1);
                 INSERT INTO history_visits (id, history_item, visit_time, title) VALUES
                    (1, 1, 100, 'Old Apple'),
                    (2, 1, 721692800, 'Apple'),
                    (3, 2, 10, 'Example');",
            )
            .unwrap();
        drop(connection);
        let entries = read_safari_history(&path).unwrap();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].url, "https://apple.com");
        assert_eq!(entries[0].title, "Apple");
        assert_eq!(entries[0].browser, "Safari");
        assert_eq!(entries[0].visit_count, 2);
        assert_eq!(entries[0].last_visit_unix_us, 1_700_000_000_000_000);
    }

    #[test]
    fn firefox_history_skips_unvisited_and_place_urls_while_locked() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("places.sqlite");
        let connection = rusqlite::Connection::open(&path).unwrap();
        connection
            .execute_batch(
                "CREATE TABLE moz_places (
                    id INTEGER PRIMARY KEY,
                    url TEXT,
                    title TEXT,
                    visit_count INTEGER,
                    last_visit_date INTEGER
                 );
                 INSERT INTO moz_places (id, url, title, visit_count, last_visit_date) VALUES
                    (1, 'https://mozilla.org', 'Mozilla', 4, 1700000000000000),
                    (2, 'https://unused.example', 'Unused', 0, 1800000000000000),
                    (3, 'place:type=folder', 'Folder', 3, 1800000000000000),
                    (4, 'https://older.example', NULL, 1, 100);",
            )
            .unwrap();
        connection.execute_batch("BEGIN EXCLUSIVE").unwrap();
        let entries = read_firefox_history(&path).unwrap();
        drop(connection);
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].title, "Mozilla");
        assert_eq!(entries[0].url, "https://mozilla.org");
        assert_eq!(entries[0].browser, "Firefox");
        assert_eq!(entries[0].visit_count, 4);
        assert_eq!(entries[1].title, "");
        assert_eq!(entries[1].url, "https://older.example");
        let items = items_from_history(&entries, "older");
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].title, "https://older.example");
    }

    #[tokio::test]
    async fn enabled_sources_filter_history_and_toggles_drop_the_cache() {
        let root = tempfile::tempdir().unwrap();
        let chrome = root.path().join("chrome").join("Default").join("History");
        write_chromium_history(
            &chrome,
            &[(
                0,
                "https://chrome.example/rust",
                "Chrome Rust",
                13_344_473_600_000_000,
            )],
        );
        let firefox_dir = root.path().join("firefox").join("profile");
        std::fs::create_dir_all(&firefox_dir).unwrap();
        let places = firefox_dir.join("places.sqlite");
        let connection = rusqlite::Connection::open(&places).unwrap();
        connection
            .execute_batch(
                "CREATE TABLE moz_places (id INTEGER PRIMARY KEY, url TEXT, title TEXT, visit_count INTEGER, last_visit_date INTEGER);
                 INSERT INTO moz_places (id, url, title, visit_count, last_visit_date)
                 VALUES (1, 'https://firefox.example/rust', 'Firefox Rust', 2, 1700000000000000);",
            )
            .unwrap();
        drop(connection);
        let config = tempfile::tempdir().unwrap();
        let sources = Arc::new(BrowserSourceStore::new(config.path()));
        let plugin = BrowserHistoryPlugin::with_roots(
            Arc::clone(&sources),
            HistoryRoots {
                chromium: vec![ChromiumInstall {
                    id: "chrome",
                    name: "Chrome",
                    user_data_dir: root.path().join("chrome"),
                }],
                safari_history: None,
                firefox_profiles: Some(root.path().join("firefox")),
            },
        );
        let cancel = CancellationToken::new();
        let all = plugin.run_query(&ctx(""), &cancel).await;
        assert!(
            all.iter()
                .any(|item| item.badge.as_deref() == Some("Chrome"))
        );
        assert!(
            all.iter()
                .any(|item| item.badge.as_deref() == Some("Firefox"))
        );
        let cached = plugin.run_query(&ctx("missing-marker"), &cancel).await;
        assert!(cached.is_empty());
        sources.set_enabled("firefox", false).unwrap();
        let filtered = plugin.run_query(&ctx(""), &cancel).await;
        assert!(
            filtered
                .iter()
                .all(|item| item.badge.as_deref() != Some("Firefox"))
        );
        assert!(filtered.iter().any(|item| item.url_is_chrome()));
        let cancelled = CancellationToken::new();
        cancelled.cancel();
        assert!(plugin.run_query(&ctx(""), &cancelled).await.is_empty());
    }

    trait ChromeUrl {
        fn url_is_chrome(&self) -> bool;
    }

    impl ChromeUrl for SearchItem {
        fn url_is_chrome(&self) -> bool {
            matches!(&self.primary_action, ItemAction::OpenUrl { url } if url.contains("chrome.example"))
        }
    }
}
