use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

use nucleo_matcher::{Config, Matcher};
use serde::{Deserialize, Serialize};

use super::macos::collect_macos_apps;
use super::rank::{PrecomputedAppMeta, QueryPrep, app_item_with_id, match_base_prepared};
use super::windows::collect_windows_apps;
use super::xdg::collect_xdg_apps;
use crate::model::SearchItem;

thread_local! {
    static MATCHER_SCRATCH: RefCell<(Matcher, Vec<char>)> =
        RefCell::new((new_matcher(), Vec::new()));
}

/// One indexed application or settings pane.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppEntry {
    pub name: String,
    pub path: String,
    pub bundle_id: Option<String>,
    pub is_setting: bool,
    pub keywords: Vec<String>,
}

/// Stateless in-memory application catalog.
///
/// Persistent launch frecency and 2-consecutive-launch latches live in
/// [`crate::engine::FrecencyStore`] so learned ranking never gets clamped away
/// by global tier normalization and survives both restarts and `reload_apps()`.
#[derive(Debug, Default)]
pub struct AppIndex {
    entries: Vec<AppEntry>,
    meta: Vec<PrecomputedAppMeta>,
    id_map: HashMap<String, usize>,
    #[cfg(test)]
    test_launches: Option<TestLaunchState>,
}

impl AppIndex {
    /// Scans macOS bundles, Windows Start Menu/Appx/Programs, or Linux XDG/Flatpak/Snap entries.
    pub fn scan_system() -> Self {
        if let Some(fixture) = crate::bdd_fixture::active()
            && let Some(entries) = fixture.apps()
        {
            return Self::from_entries(entries);
        }
        let entries = if cfg!(target_os = "macos") {
            collect_macos_apps()
        } else if cfg!(target_os = "windows") {
            collect_windows_apps()
        } else {
            collect_xdg_apps()
        };
        Self::from_entries(entries)
    }

    /// Builds an index, keeping the first entry for each normalized path and precomputing
    /// immutable search metadata (`O(1)` ID lookup + zero-alloc acronym/CJK indices).
    pub fn from_entries(entries: Vec<AppEntry>) -> Self {
        let mut seen = HashSet::with_capacity(entries.len());
        let mut unique = Vec::with_capacity(entries.len());
        let mut meta = Vec::with_capacity(entries.len());
        let mut id_map = HashMap::with_capacity(entries.len());
        for entry in entries {
            if seen.insert(normalized_dedup_path(&entry.path)) {
                let idx = unique.len();
                let pre = PrecomputedAppMeta::from_entry(&entry);
                id_map.insert(pre.id.clone(), idx);
                meta.push(pre);
                unique.push(entry);
            }
        }
        Self {
            entries: unique,
            meta,
            id_map,
            #[cfg(test)]
            test_launches: None,
        }
    }

    /// Indexed entries after path de-duplication.
    pub fn entries(&self) -> &[AppEntry] {
        &self.entries
    }

    /// Looks up a single indexed item by its `app:<path>` or `setting:<path>` identifier in O(1).
    pub(crate) fn item_by_id(&self, id: &str, score: i64) -> Option<SearchItem> {
        let &idx = self.id_map.get(id)?;
        Some(app_item_with_id(
            &self.entries[idx],
            &self.meta[idx].id,
            score,
        ))
    }

    /// True when `query` matches camelCase, PascalCase, or word initials of `text`.
    pub(crate) fn matches_camel_acronym(text: &str, query: &str) -> bool {
        super::rank::matches_camel_acronym(text, query)
    }

    /// Fuzzy-, Pinyin-, and camelCase-matches app names and keywords.
    pub fn search(&self, query: &str, limit: usize) -> Vec<SearchItem> {
        let query = query.trim();
        if query.is_empty() || limit == 0 || self.entries.is_empty() {
            return Vec::new();
        }
        let prep = QueryPrep::new(query);
        let mut ranked: Vec<(usize, i64)> = with_matcher_scratch(|matcher, buffer| {
            self.entries
                .iter()
                .zip(self.meta.iter())
                .enumerate()
                .filter_map(|(idx, (entry, meta))| {
                    let base = match_base_prepared(entry, meta, &prep, matcher, buffer)?;
                    Some((idx, base))
                })
                .collect()
        });

        #[cfg(test)]
        if let Some(state) = &self.test_launches {
            return state.finish_search(
                &self.entries,
                &self.meta,
                &self.id_map,
                query,
                ranked,
                limit,
            );
        }

        let cmp = |&(left_idx, left_score): &(usize, i64),
                   &(right_idx, right_score): &(usize, i64)| {
            right_score
                .cmp(&left_score)
                .then_with(|| self.meta[left_idx].id.cmp(&self.meta[right_idx].id))
        };
        if ranked.len() > limit {
            ranked.select_nth_unstable_by(limit - 1, cmp);
            ranked.truncate(limit);
        }
        ranked.sort_unstable_by(cmp);
        ranked
            .into_iter()
            .map(|(idx, score)| app_item_with_id(&self.entries[idx], &self.meta[idx].id, score))
            .collect()
    }

    #[cfg(test)]
    pub fn record_launch(&mut self, query: &str, item_id: &str) {
        self.test_launches
            .get_or_insert_with(TestLaunchState::default)
            .record(query, item_id);
    }
}

fn normalized_dedup_path(path: &str) -> String {
    let trimmed = path.trim();
    let bytes = trimmed.as_bytes();
    let is_windows_drive = bytes.len() >= 2
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && bytes.get(2).is_none_or(|b| matches!(b, b'\\' | b'/'));
    let is_unc = trimmed.starts_with(r"\\");
    if is_windows_drive || is_unc {
        let mut norm = trimmed.replace('\\', "/").to_ascii_lowercase();
        while norm.len() > 3 && norm.ends_with('/') {
            norm.pop();
        }
        return norm;
    }
    if trimmed.len() > 1 && trimmed.ends_with('/') {
        return trimmed.trim_end_matches('/').to_owned();
    }
    trimmed.to_owned()
}

fn new_matcher() -> Matcher {
    let mut config = Config::DEFAULT;
    config.prefer_prefix = true;
    Matcher::new(config)
}

fn with_matcher_scratch<R>(f: impl FnOnce(&mut Matcher, &mut Vec<char>) -> R) -> R {
    MATCHER_SCRATCH.with(|cell| match cell.try_borrow_mut() {
        Ok(mut guard) => {
            let (matcher, buffer) = &mut *guard;
            buffer.clear();
            f(matcher, buffer)
        }
        Err(_) => {
            let mut matcher = new_matcher();
            let mut buffer = Vec::new();
            f(&mut matcher, &mut buffer)
        }
    })
}

#[cfg(test)]
#[derive(Debug, Default)]
struct TestLaunchState {
    launches: HashMap<(String, String), (u32, u64)>,
    frequency: HashMap<String, u32>,
    recency: std::collections::VecDeque<String>,
    seq: u64,
}

#[cfg(test)]
impl TestLaunchState {
    fn record(&mut self, query: &str, item_id: &str) {
        let (q, id) = normalize_test_args(query, item_id);
        if q.is_empty() || id.is_empty() {
            return;
        }
        self.seq = self.seq.saturating_add(1);
        let stat = self.launches.entry((q, id.clone())).or_default();
        stat.0 = stat.0.saturating_add(1);
        stat.1 = self.seq;
        let freq = self.frequency.entry(id.clone()).or_insert(0);
        *freq = freq.saturating_add(1);
        self.recency.retain(|existing| existing != &id);
        self.recency.push_front(id);
        while self.recency.len() > 24 {
            self.recency.pop_back();
        }
    }

    fn finish_search(
        &self,
        entries: &[AppEntry],
        meta: &[PrecomputedAppMeta],
        id_map: &HashMap<String, usize>,
        query: &str,
        mut ranked: Vec<(usize, i64)>,
        limit: usize,
    ) -> Vec<SearchItem> {
        let norm = query.trim().to_lowercase();
        let latch = self.winner(&norm);
        if let Some(latch_id) = &latch
            && let Some(&latch_idx) = id_map.get(latch_id)
            && !ranked.iter().any(|&(idx, _)| idx == latch_idx)
        {
            ranked.push((latch_idx, 0));
        }
        let mut items: Vec<SearchItem> = ranked
            .into_iter()
            .map(|(idx, base)| {
                let id = &meta[idx].id;
                let freq = self.frequency.get(id).copied().unwrap_or(0).min(24);
                let rec = self
                    .recency
                    .iter()
                    .position(|x| x == id)
                    .and_then(|i| i64::try_from(i).ok())
                    .map_or(0, |i| if i < 24 { 24 - i } else { 0 });
                let mut score = base + (i64::from(freq) + rec).min((base / 5).clamp(0, 48));
                if latch.as_deref() == Some(id.as_str()) {
                    score += 100_000;
                }
                app_item_with_id(&entries[idx], id, score)
            })
            .collect();
        items.sort_by(|l, r| r.score.cmp(&l.score).then_with(|| l.id.cmp(&r.id)));
        items.truncate(limit);
        items
    }

    fn winner(&self, query: &str) -> Option<String> {
        let mut best: Option<(u32, usize, u64, String)> = None;
        for ((rq, id), (count, seq)) in &self.launches {
            if rq != query || *count < 2 {
                continue;
            }
            let rec = self
                .recency
                .iter()
                .position(|x| x == id)
                .unwrap_or(usize::MAX);
            let better = best.as_ref().is_none_or(|(bc, br, bs, _)| {
                *count > *bc
                    || (*count == *bc && rec < *br)
                    || (*count == *bc && rec == *br && *seq > *bs)
            });
            if better {
                best = Some((*count, rec, *seq, id.clone()));
            }
        }
        best.map(|(_, _, _, id)| id)
    }
}

#[cfg(test)]
fn normalize_test_args(query: &str, item_id: &str) -> (String, String) {
    let is_id = |v: &str| {
        let t = v.trim();
        (t.len() >= 4 && t[..4].eq_ignore_ascii_case("app:"))
            || (t.len() >= 8 && t[..8].eq_ignore_ascii_case("setting:"))
    };
    let (q, id) = if is_id(query) && !is_id(item_id) {
        (item_id, query)
    } else {
        (query, item_id)
    };
    (q.trim().to_lowercase(), id.trim().to_string())
}

#[cfg(test)]
pub(super) fn scratch_buffer_meta() -> (usize, usize) {
    MATCHER_SCRATCH.with(|cell| {
        let guard = cell.borrow();
        (guard.1.as_ptr() as usize, guard.1.capacity())
    })
}

#[cfg(test)]
pub(super) fn assert_scratch_clears_on_entry() {
    with_matcher_scratch(|_, buf| assert!(buf.is_empty(), "scratch buffer must clear"));
}
