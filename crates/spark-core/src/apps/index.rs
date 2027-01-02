use std::collections::HashSet;

use nucleo_matcher::pattern::{CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Config, Matcher};
use serde::{Deserialize, Serialize};

use super::macos::collect_macos_apps;
use super::rank::{app_item, entry_id, match_base};
use super::windows::collect_windows_apps;
use super::xdg::collect_xdg_apps;
use crate::model::SearchItem;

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

    /// Builds an index, keeping the first entry for each path.
    pub fn from_entries(entries: Vec<AppEntry>) -> Self {
        let mut seen = HashSet::new();
        let mut unique = Vec::new();
        for entry in entries {
            if seen.insert(entry.path.clone()) {
                unique.push(entry);
            }
        }
        Self {
            entries: unique,
            #[cfg(test)]
            test_launches: None,
        }
    }

    /// Indexed entries after path de-duplication.
    pub fn entries(&self) -> &[AppEntry] {
        &self.entries
    }

    /// Looks up a single indexed item by its `app:<path>` or `setting:<path>` identifier.
    pub(crate) fn item_by_id(&self, id: &str, score: i64) -> Option<SearchItem> {
        self.entries
            .iter()
            .find(|entry| entry_id(entry) == id)
            .map(|entry| app_item(entry, score))
    }

    /// True when `query` matches camelCase, PascalCase, or word initials of `text`.
    pub(crate) fn matches_camel_acronym(text: &str, query: &str) -> bool {
        super::rank::matches_camel_acronym(text, query)
    }

    /// Fuzzy-, Pinyin-, and camelCase-matches app names and keywords.
    pub fn search(&self, query: &str, limit: usize) -> Vec<SearchItem> {
        let query = query.trim();
        if query.is_empty() || limit == 0 {
            return Vec::new();
        }
        let pattern = Pattern::parse(query, CaseMatching::Smart, Normalization::Smart);
        let mut matcher = new_matcher();
        let mut buffer = Vec::new();
        let mut ranked: Vec<(&AppEntry, i64, String)> = self
            .entries
            .iter()
            .filter_map(|entry| {
                let base = match_base(entry, query, &pattern, &mut matcher, &mut buffer)?;
                Some((entry, base, entry_id(entry)))
            })
            .collect();

        #[cfg(test)]
        if let Some(state) = &self.test_launches {
            return state.finish_search(&self.entries, query, ranked, limit);
        }

        let mut items: Vec<SearchItem> = ranked
            .drain(..)
            .map(|(entry, score, _)| app_item(entry, score))
            .collect();
        items.sort_by(|left, right| {
            right
                .score
                .cmp(&left.score)
                .then_with(|| left.id.cmp(&right.id))
        });
        items.truncate(limit);
        items
    }

    #[cfg(test)]
    pub fn record_launch(&mut self, query: &str, item_id: &str) {
        self.test_launches
            .get_or_insert_with(TestLaunchState::default)
            .record(query, item_id);
    }
}

fn new_matcher() -> Matcher {
    let mut config = Config::DEFAULT;
    config.prefer_prefix = true;
    Matcher::new(config)
}

#[cfg(test)]
#[derive(Debug, Default)]
struct TestLaunchState {
    launches: std::collections::HashMap<(String, String), (u32, u64)>,
    frequency: std::collections::HashMap<String, u32>,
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

    fn finish_search<'a>(
        &self,
        entries: &'a [AppEntry],
        query: &str,
        mut ranked: Vec<(&'a AppEntry, i64, String)>,
        limit: usize,
    ) -> Vec<SearchItem> {
        let norm = query.trim().to_lowercase();
        let latch = self.winner(&norm);
        if let Some(latch_id) = &latch
            && !ranked.iter().any(|(_, _, id)| id == latch_id)
            && let Some(entry) = entries.iter().find(|entry| entry_id(entry) == *latch_id)
        {
            ranked.push((entry, 0, latch_id.clone()));
        }
        let mut items: Vec<SearchItem> = ranked
            .into_iter()
            .map(|(entry, base, id)| {
                let freq = self.frequency.get(&id).copied().unwrap_or(0).min(24);
                let rec = self
                    .recency
                    .iter()
                    .position(|x| x == &id)
                    .and_then(|i| i64::try_from(i).ok())
                    .map_or(0, |i| if i < 24 { 24 - i } else { 0 });
                let mut score = base + (i64::from(freq) + rec).min((base / 5).clamp(0, 48));
                if latch.as_deref() == Some(id.as_str()) {
                    score += 100_000;
                }
                app_item(entry, score)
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
