//! Persistent SQLite-backed query history store with a copy-on-write MRU cache.

use std::path::Path;
use std::sync::{Arc, Mutex};

use anyhow::Context;
use rusqlite::{Connection, params};

use super::filter::{DEFAULT_MAX_ENTRIES, normalize_query, normalize_trigger_kind, should_record};
use super::store_sql::{
    HISTORY_FILE_NAME, default_history_data_dir, delete_ids_sql, init_schema, load_all_rows,
    persist_upsert,
};
use super::{AutosuggestEngine, AutosuggestMatch, HistorySearchHit};

pub(crate) use super::store_sql::now_unix_ms;

/// One persisted launcher query history entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueryHistoryEntry {
    pub id: i64,
    pub query: String,
    pub query_norm: String,
    pub trigger_kind: Option<String>,
    pub use_count: u32,
    pub last_used_ms: i64,
    pub created_ms: i64,
}

/// Configuration for [`QueryHistoryStore`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueryHistoryConfig {
    pub max_entries: usize,
    pub enabled: bool,
}

impl Default for QueryHistoryConfig {
    fn default() -> Self {
        Self {
            max_entries: DEFAULT_MAX_ENTRIES,
            enabled: true,
        }
    }
}

struct HistoryInner {
    conn: Option<Connection>,
    /// Kept sorted in MRU order (`last_used_ms DESC, id DESC`) behind an `Arc`
    /// so read-path callers (`suggest`, `search_history`, `HistoryNavigator`)
    /// share an immutable snapshot in O(1) with zero heap allocations.
    entries: Arc<Vec<QueryHistoryEntry>>,
    next_id: i64,
    config: QueryHistoryConfig,
}

impl HistoryInner {
    fn sort_mru(&mut self) {
        Arc::make_mut(&mut self.entries).sort_by(|left, right| {
            right
                .last_used_ms
                .cmp(&left.last_used_ms)
                .then_with(|| right.id.cmp(&left.id))
        });
    }

    fn prune_excess(&mut self) -> Vec<i64> {
        let cap = self.config.max_entries;
        if self.entries.len() <= cap {
            return Vec::new();
        }
        // Evict lowest-value rows first: oldest `last_used_ms`, ties by `use_count` and `id`.
        let mut order: Vec<usize> = (0..self.entries.len()).collect();
        order.sort_by(|&a, &b| {
            let ea = &self.entries[a];
            let eb = &self.entries[b];
            ea.last_used_ms
                .cmp(&eb.last_used_ms)
                .then_with(|| ea.use_count.cmp(&eb.use_count))
                .then_with(|| ea.id.cmp(&eb.id))
        });
        let remove_count = self.entries.len() - cap;
        let remove_ids: Vec<i64> = order
            .into_iter()
            .take(remove_count)
            .map(|idx| self.entries[idx].id)
            .collect();
        Arc::make_mut(&mut self.entries).retain(|entry| !remove_ids.contains(&entry.id));
        self.sort_mru();
        remove_ids
    }
}

/// Thread-safe persistent SQLite query history store with a sub-millisecond MRU cache.
pub struct QueryHistoryStore {
    inner: Mutex<HistoryInner>,
}

impl QueryHistoryStore {
    /// Opens or creates `<path>` (`query_history.sqlite`) in WAL mode using default config.
    pub fn open(path: &Path) -> anyhow::Result<Self> {
        Self::open_with_config(path, QueryHistoryConfig::default())
    }

    /// Opens or creates `<path>` in WAL mode with explicit [`QueryHistoryConfig`].
    pub fn open_with_config(path: &Path, config: QueryHistoryConfig) -> anyhow::Result<Self> {
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent).with_context(|| {
                format!(
                    "failed to create query history directory {}",
                    parent.display()
                )
            })?;
        }
        let conn = Connection::open(path)
            .with_context(|| format!("failed to open query history database {}", path.display()))?;
        init_schema(&conn, true)?;
        let entries = load_all_rows(&conn)?;
        let next_id = entries.iter().map(|e| e.id).max().unwrap_or(0) + 1;
        let mut inner = HistoryInner {
            conn: Some(conn),
            entries: Arc::new(entries),
            next_id,
            config,
        };
        inner.sort_mru();
        let evicted = inner.prune_excess();
        if !evicted.is_empty()
            && let Some(conn) = inner.conn.as_mut()
        {
            let _ = delete_ids_sql(conn, &evicted);
        }
        Ok(Self {
            inner: Mutex::new(inner),
        })
    }

    /// Opens an isolated in-memory SQLite query history store for deterministic tests.
    pub fn in_memory() -> Self {
        Self::in_memory_with_config(QueryHistoryConfig::default())
    }

    /// Opens an isolated in-memory SQLite store with explicit [`QueryHistoryConfig`].
    pub fn in_memory_with_config(config: QueryHistoryConfig) -> Self {
        let conn = Connection::open_in_memory().expect("open in-memory query history sqlite");
        init_schema(&conn, false).expect("initialize in-memory query history schema");
        Self {
            inner: Mutex::new(HistoryInner {
                conn: Some(conn),
                entries: Arc::new(Vec::new()),
                next_id: 1,
                config,
            }),
        }
    }

    /// Opens `<data_dir>/query_history.sqlite`, falling back to [`Self::in_memory`] when
    /// running under tests or when the data directory is unavailable.
    pub fn open_default() -> Self {
        let Some(data_dir) = default_history_data_dir() else {
            return Self::in_memory();
        };
        match Self::open(&data_dir.join(HISTORY_FILE_NAME)) {
            Ok(store) => store,
            Err(_) => Self::in_memory(),
        }
    }

    /// Records a query at the current wall-clock millisecond timestamp.
    ///
    /// Returns `Some(entry)` when recorded/updated, or `None` when disabled or rejected
    /// by the privacy/noise filter.
    pub fn record(&self, query: &str, trigger_kind: Option<&str>) -> Option<QueryHistoryEntry> {
        self.record_at(query, trigger_kind, now_unix_ms())
    }

    /// Deterministic variant of [`Self::record`] using an explicit `now_ms` timestamp.
    pub fn record_at(
        &self,
        query: &str,
        trigger_kind: Option<&str>,
        now_ms: i64,
    ) -> Option<QueryHistoryEntry> {
        if !should_record(query, trigger_kind) {
            return None;
        }
        let trimmed = query.trim();
        let query_norm = normalize_query(trimmed);
        let trigger_norm = normalize_trigger_kind(trigger_kind);

        let mut guard = self.lock();
        if !guard.config.enabled || guard.config.max_entries == 0 {
            return None;
        }

        let existing_idx = guard
            .entries
            .iter()
            .position(|entry| entry.query_norm == query_norm);
        let entry = if let Some(idx) = existing_idx {
            let entries = Arc::make_mut(&mut guard.entries);
            let existing = &mut entries[idx];
            existing.query = trimmed.to_string();
            existing.trigger_kind = trigger_norm;
            existing.use_count = existing.use_count.saturating_add(1);
            existing.last_used_ms = now_ms;
            existing.clone()
        } else {
            let id = guard.next_id;
            guard.next_id = guard.next_id.saturating_add(1);
            let created = QueryHistoryEntry {
                id,
                query: trimmed.to_string(),
                query_norm,
                trigger_kind: trigger_norm,
                use_count: 1,
                last_used_ms: now_ms,
                created_ms: now_ms,
            };
            Arc::make_mut(&mut guard.entries).push(created.clone());
            created
        };

        guard.sort_mru();
        let evicted = guard.prune_excess();
        if let Some(conn) = guard.conn.as_mut() {
            let _ = persist_upsert(conn, &entry);
            if !evicted.is_empty() {
                let _ = delete_ids_sql(conn, &evicted);
            }
        }
        Some(entry)
    }

    /// Deletes a single entry by its `id`. Returns `true` if a row was removed.
    pub fn delete(&self, id: i64) -> bool {
        let mut guard = self.lock();
        if !guard.entries.iter().any(|entry| entry.id == id) {
            return false;
        }
        Arc::make_mut(&mut guard.entries).retain(|entry| entry.id != id);
        if let Some(conn) = guard.conn.as_mut() {
            let _ = conn.execute("DELETE FROM query_history WHERE id = ?1", params![id]);
        }
        true
    }

    /// Deletes the entry matching `query` (case-insensitive, trimmed). Returns `true` if removed.
    pub fn delete_query(&self, query: &str) -> bool {
        let target = normalize_query(query);
        if target.is_empty() {
            return false;
        }
        let mut guard = self.lock();
        let removed_ids: Vec<i64> = guard
            .entries
            .iter()
            .filter(|entry| entry.query_norm == target)
            .map(|entry| entry.id)
            .collect();
        if removed_ids.is_empty() {
            return false;
        }
        Arc::make_mut(&mut guard.entries).retain(|entry| entry.query_norm != target);
        if let Some(conn) = guard.conn.as_mut() {
            let _ = delete_ids_sql(conn, &removed_ids);
        }
        true
    }

    /// Clears all persisted and cached query history entries.
    pub fn clear(&self) {
        let mut guard = self.lock();
        if !guard.entries.is_empty() {
            if let Some(entries) = Arc::get_mut(&mut guard.entries) {
                entries.clear();
            } else {
                guard.entries = Arc::new(Vec::new());
            }
        }
        if let Some(conn) = guard.conn.as_mut() {
            let _ = conn.execute("DELETE FROM query_history", []);
        }
    }

    /// Number of stored history entries.
    pub fn len(&self) -> usize {
        self.lock().entries.len()
    }

    /// Returns `true` when there are no stored history entries.
    pub fn is_empty(&self) -> bool {
        self.lock().entries.is_empty()
    }

    /// Returns up to `limit` entries in MRU order (`last_used_ms DESC, id DESC`).
    pub fn recent(&self, limit: usize) -> Vec<QueryHistoryEntry> {
        if limit == 0 {
            return Vec::new();
        }
        let entries = self.snapshot_arc();
        entries.iter().take(limit).cloned().collect()
    }

    /// Returns a zero-allocation `Arc` handle to the current immutable MRU snapshot.
    ///
    /// Subsequent mutations (`record`, `delete`, `clear`, `set_max_entries`) perform
    /// copy-on-write via [`Arc::make_mut`], leaving previously acquired snapshots untouched.
    pub fn snapshot_arc(&self) -> Arc<Vec<QueryHistoryEntry>> {
        Arc::clone(&self.lock().entries)
    }

    /// Returns a cloned MRU snapshot of all entries.
    pub fn snapshot(&self) -> Vec<QueryHistoryEntry> {
        (*self.snapshot_arc()).clone()
    }

    /// Finds the best inline ghost suggestion for `prefix` without cloning the MRU cache.
    pub fn suggest(&self, prefix: &str) -> Option<AutosuggestMatch> {
        AutosuggestEngine::suggest(prefix, self)
    }

    /// Deterministic variant of [`Self::suggest`] evaluated at `now_ms`.
    pub fn suggest_at(&self, prefix: &str, now_ms: i64) -> Option<AutosuggestMatch> {
        AutosuggestEngine::suggest_at(prefix, self, now_ms)
    }

    /// Searches history in `Ctrl+R` fuzzy reverse-search order without cloning the MRU cache.
    pub fn search_history(&self, query: &str, limit: usize) -> Vec<HistorySearchHit> {
        super::search_history(self, query, limit)
    }

    /// Returns the configured max entry cap.
    pub fn max_entries(&self) -> usize {
        self.lock().config.max_entries
    }

    /// Updates the max entry cap and immediately evicts excess rows if needed.
    pub fn set_max_entries(&self, max_entries: usize) {
        let mut guard = self.lock();
        guard.config.max_entries = max_entries;
        let evicted = guard.prune_excess();
        if !evicted.is_empty()
            && let Some(conn) = guard.conn.as_mut()
        {
            let _ = delete_ids_sql(conn, &evicted);
        }
    }

    /// Returns whether recording is currently enabled.
    pub fn is_enabled(&self) -> bool {
        self.lock().config.enabled
    }

    /// Enables or disables recording new queries without deleting existing history.
    pub fn set_enabled(&self, enabled: bool) {
        self.lock().config.enabled = enabled;
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HistoryInner> {
        self.inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}
