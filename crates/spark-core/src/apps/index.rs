use std::collections::{HashMap, HashSet, VecDeque};

use nucleo_matcher::pattern::{CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Config, Matcher};
use serde::{Deserialize, Serialize};

use super::macos::collect_macos_apps;
use super::rank::{app_item, entry_id, match_base};
use super::windows::collect_windows_apps;
use super::xdg::collect_xdg_apps;
use crate::model::SearchItem;

const LATCH_BONUS: i64 = 100_000;
const LATCH_MIN_LAUNCHES: u32 = 2;
const RECENCY_LIMIT: usize = 24;

/// One indexed application or settings pane.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppEntry {
    pub name: String,
    pub path: String,
    pub bundle_id: Option<String>,
    pub is_setting: bool,
    pub keywords: Vec<String>,
}

#[derive(Debug, Default)]
struct QueryLaunch {
    count: u32,
    seq: u64,
}

/// In-memory application catalog plus launch memory for ranking.
#[derive(Debug, Default)]
pub struct AppIndex {
    entries: Vec<AppEntry>,
    launches: HashMap<(String, String), QueryLaunch>,
    frequency: HashMap<String, u32>,
    recency: VecDeque<String>,
    launch_seq: u64,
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
            ..Self::default()
        }
    }

    /// Indexed entries after path de-duplication.
    pub fn entries(&self) -> &[AppEntry] {
        &self.entries
    }

    /// Fuzzy-matches names and keywords, then applies latching and a bounded MRLU boost.
    pub fn search(&self, query: &str, limit: usize) -> Vec<SearchItem> {
        let query = query.trim();
        if query.is_empty() || limit == 0 {
            return Vec::new();
        }
        let pattern = Pattern::parse(query, CaseMatching::Smart, Normalization::Smart);
        let mut matcher = new_matcher();
        let mut buffer = Vec::new();
        let latch = self.latch_winner(&normalize_query(query));
        let mut ranked = self.fuzzy_matches(query, &pattern, &mut matcher, &mut buffer);
        self.inject_latch(&latch, &mut ranked);
        let mut items = self.rank_matches(ranked, latch.as_deref());
        items.truncate(limit);
        items
    }

    /// Remembers a launch. Accepts either `(query, item_id)` or `(item_id, query)`.
    pub fn record_launch(&mut self, query: &str, item_id: &str) {
        let (query, item_id) = normalize_launch_args(query, item_id);
        if query.is_empty() || item_id.is_empty() {
            return;
        }
        let stat = self.launches.entry((query, item_id.clone())).or_default();
        stat.count = stat.count.saturating_add(1);
        self.launch_seq = self.launch_seq.saturating_add(1);
        stat.seq = self.launch_seq;
        let frequency = self.frequency.entry(item_id.clone()).or_insert(0);
        *frequency = frequency.saturating_add(1);
        self.recency.retain(|existing| existing != &item_id);
        self.recency.push_front(item_id);
        while self.recency.len() > RECENCY_LIMIT {
            self.recency.pop_back();
        }
    }

    fn fuzzy_matches<'a>(
        &'a self,
        query: &str,
        pattern: &Pattern,
        matcher: &mut Matcher,
        buffer: &mut Vec<char>,
    ) -> Vec<(&'a AppEntry, i64, String)> {
        self.entries
            .iter()
            .filter_map(|entry| {
                let base = match_base(entry, query, pattern, matcher, buffer)?;
                Some((entry, base, entry_id(entry)))
            })
            .collect()
    }

    fn inject_latch<'a>(
        &'a self,
        latch: &Option<String>,
        ranked: &mut Vec<(&'a AppEntry, i64, String)>,
    ) {
        let Some(latch_id) = latch else {
            return;
        };
        if ranked.iter().any(|(_, _, id)| id == latch_id) {
            return;
        }
        let Some(entry) = self
            .entries
            .iter()
            .find(|entry| entry_id(entry) == *latch_id)
        else {
            return;
        };
        ranked.push((entry, 0, latch_id.clone()));
    }

    fn rank_matches(
        &self,
        ranked: Vec<(&AppEntry, i64, String)>,
        latch: Option<&str>,
    ) -> Vec<SearchItem> {
        let mut items: Vec<SearchItem> = ranked
            .into_iter()
            .map(|(entry, base, id)| {
                let mut score = base + self.usage_boost(&id, base);
                if latch == Some(id.as_str()) {
                    score += LATCH_BONUS;
                }
                app_item(entry, score)
            })
            .collect();
        items.sort_by(|left, right| {
            right
                .score
                .cmp(&left.score)
                .then_with(|| left.id.cmp(&right.id))
        });
        items
    }

    fn latch_winner(&self, query: &str) -> Option<String> {
        let mut best: Option<(u32, usize, u64, String)> = None;
        for ((recorded_query, item_id), stat) in &self.launches {
            if recorded_query != query || stat.count < LATCH_MIN_LAUNCHES {
                continue;
            }
            let recency = self
                .recency
                .iter()
                .position(|existing| existing == item_id)
                .unwrap_or(usize::MAX);
            if latch_is_better(stat, recency, best.as_ref()) {
                best = Some((stat.count, recency, stat.seq, item_id.clone()));
            }
        }
        best.map(|(_, _, _, id)| id)
    }

    fn usage_boost(&self, item_id: &str, base: i64) -> i64 {
        let freq = self.frequency.get(item_id).copied().unwrap_or(0).min(24);
        let raw = i64::from(freq) + self.recency_points(item_id);
        let cap = (base / 5).clamp(0, 48);
        raw.min(cap)
    }

    fn recency_points(&self, item_id: &str) -> i64 {
        let Some(index) = self.recency.iter().position(|existing| existing == item_id) else {
            return 0;
        };
        let index = i64::try_from(index).unwrap_or(i64::MAX);
        if index < 24 { 24 - index } else { 0 }
    }
}

fn latch_is_better(
    stat: &QueryLaunch,
    recency: usize,
    best: Option<&(u32, usize, u64, String)>,
) -> bool {
    let Some((count, rank, seq, _)) = best else {
        return true;
    };
    stat.count > *count
        || (stat.count == *count && recency < *rank)
        || (stat.count == *count && recency == *rank && stat.seq > *seq)
}

fn normalize_launch_args(query: &str, item_id: &str) -> (String, String) {
    let (query, item_id) = if looks_like_item_id(query) && !looks_like_item_id(item_id) {
        (item_id, query)
    } else {
        (query, item_id)
    };
    (normalize_query(query), item_id.trim().to_string())
}

fn looks_like_item_id(value: &str) -> bool {
    let value = value.trim();
    has_prefix_ignore_ascii(value, "app:") || has_prefix_ignore_ascii(value, "setting:")
}

fn has_prefix_ignore_ascii(value: &str, prefix: &str) -> bool {
    value.len() >= prefix.len() && value[..prefix.len()].eq_ignore_ascii_case(prefix)
}

fn normalize_query(query: &str) -> String {
    query.trim().to_lowercase()
}

fn new_matcher() -> Matcher {
    let mut config = Config::DEFAULT;
    config.prefer_prefix = true;
    Matcher::new(config)
}
