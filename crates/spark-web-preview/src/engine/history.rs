//! Zsh-style synthetic query history store and inline ghost autosuggestions.

use super::history_nav::strip_prefix_ci;
use super::history_search::{
    HistoryMatchTier, HistorySearchHit, score_entry, split_highlighted_spans,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QueryHistoryEntry {
    pub id: u64,
    pub query: String,
    pub category: String,
    pub summary: String,
    pub use_count: u32,
    pub age_label: String,
    pub recency_tick: u64,
}

#[derive(Clone, Debug)]
pub struct QueryHistoryStore {
    entries: Vec<QueryHistoryEntry>,
    next_id: u64,
    next_tick: u64,
}

impl Default for QueryHistoryStore {
    fn default() -> Self {
        Self::seeded()
    }
}

const SYNTHETIC_SEEDS: &[(&str, &str, &str, u32, &str)] = &[
    (
        "note #work",
        "Quick Notes",
        "Filter pinned & active #work Markdown notes synced over HTTPS WebDAV",
        9,
        "2m ago",
    ),
    (
        "gpt summarize",
        "Quick AI",
        "Stream BYOK / Keychain summary for active context selection",
        7,
        "6m ago",
    ),
    (
        "= 128 * 4",
        "Calculator",
        "Evaluate inline Numbat math & unit expressions in 0ms",
        5,
        "11m ago",
    ),
    (
        "#1e293b vs #ffffff",
        "WCAG Contrast",
        "Audit WCAG 2.1 AA/AAA foreground vs background contrast ratio",
        4,
        "19m ago",
    ),
    (
        "~/projects/spark/Cargo.toml",
        "Files",
        "Jump straight to virtual workspace manifest with breadcrumb preview",
        6,
        "25m ago",
    ),
    (
        "note ship v0.4 #release",
        "Quick Notes",
        "Capture or search v0.4 release checklist items in $CONFIG/notes",
        3,
        "42m ago",
    ),
    (
        "gpt @ollama fix",
        "Quick AI",
        "Route air-gapped code patch prompt to local Ollama (127.0.0.1:11434)",
        4,
        "1h ago",
    ),
    (
        "rg GpuiGlass",
        "Live Grep",
        "Search workspace lines matching GpuiGlass with file preview",
        5,
        "2h ago",
    ),
    (
        "sys dark mode",
        "System",
        "Toggle live cross-platform macOS / Windows / GNOME appearance",
        3,
        "3h ago",
    ),
    (
        "hash sha256 draki-spark",
        "Crown Hash",
        "Compute SHA-256, BLAKE2b, and SM3 digests via pure-Rust Crown",
        2,
        "5h ago",
    ),
    (
        "dk postgres",
        "Docker",
        "Inspect and start/stop local postgres container state",
        2,
        "Yesterday",
    ),
    (
        "k8s staging-eu-west",
        "Kubernetes",
        "Switch active kubectl cluster context to staging-eu-west",
        2,
        "Yesterday",
    ),
];

impl QueryHistoryStore {
    pub fn seeded() -> Self {
        let total = SYNTHETIC_SEEDS.len() as u64;
        let entries = SYNTHETIC_SEEDS
            .iter()
            .enumerate()
            .map(
                |(idx, &(query, category, summary, use_count, age_label))| QueryHistoryEntry {
                    id: (idx as u64) + 1,
                    query: query.to_string(),
                    category: category.to_string(),
                    summary: summary.to_string(),
                    use_count,
                    age_label: age_label.to_string(),
                    recency_tick: total.saturating_sub(idx as u64),
                },
            )
            .collect();
        Self {
            entries,
            next_id: total + 1,
            next_tick: total + 1,
        }
    }

    pub fn entries_mru(&self) -> Vec<QueryHistoryEntry> {
        let mut list = self.entries.clone();
        list.sort_by(|a, b| {
            b.recency_tick
                .cmp(&a.recency_tick)
                .then_with(|| b.id.cmp(&a.id))
        });
        list
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn record(&mut self, raw_query: &str, category: &str, summary: &str) {
        let trimmed = raw_query.trim();
        if trimmed.len() < 2 {
            return;
        }
        let tick = self.next_tick;
        self.next_tick += 1;
        if let Some(existing) = self
            .entries
            .iter_mut()
            .find(|e| e.query.eq_ignore_ascii_case(trimmed))
        {
            existing.query = trimmed.to_string();
            existing.use_count = existing.use_count.saturating_add(1);
            existing.age_label = "Just now".to_string();
            existing.recency_tick = tick;
            if !category.is_empty() {
                existing.category = category.to_string();
            }
            return;
        }
        let id = self.next_id;
        self.next_id += 1;
        self.entries.push(QueryHistoryEntry {
            id,
            query: trimmed.to_string(),
            category: if category.is_empty() {
                "Launcher".to_string()
            } else {
                category.to_string()
            },
            summary: if summary.is_empty() {
                "Executed in interactive GPUI WebAssembly session".to_string()
            } else {
                summary.to_string()
            },
            use_count: 1,
            age_label: "Just now".to_string(),
            recency_tick: tick,
        });
    }

    /// Zsh-autosuggestions inline ghost suffix: returns `(ghost_suffix, full_query)`
    /// preserving the user's exact typed prefix casing.
    pub fn suggest_ghost(&self, input: &str) -> Option<(String, String)> {
        if input.is_empty() || input.trim().is_empty() {
            return None;
        }
        let mru = self.entries_mru();
        let mut best: Option<(&str, i64)> = None;
        for (rank_idx, entry) in mru.iter().enumerate() {
            let Some(suffix) = strip_prefix_ci(&entry.query, input) else {
                continue;
            };
            if suffix.is_empty() {
                continue;
            }
            let recency_score = 1_000i64.saturating_sub((rank_idx as i64) * 45);
            let freq_score = i64::from(entry.use_count.min(25)) * 28;
            let total = recency_score + freq_score;
            if best.is_none_or(|(_, prev)| total > prev) {
                best = Some((suffix, total));
            }
        }
        best.map(|(suffix, _)| (suffix.to_string(), format!("{input}{suffix}")))
    }

    pub fn search(&self, filter: &str, limit: usize) -> Vec<HistorySearchHit> {
        let mru = self.entries_mru();
        let trimmed = filter.trim();
        if trimmed.is_empty() {
            return mru
                .into_iter()
                .take(limit)
                .map(|entry| {
                    let spans = split_highlighted_spans(&entry.query, &[]);
                    HistorySearchHit {
                        entry,
                        tier: HistoryMatchTier::Mru,
                        score: 0,
                        match_ranges: Vec::new(),
                        spans,
                    }
                })
                .collect();
        }

        let needle: Vec<char> = trimmed.chars().flat_map(|c| c.to_lowercase()).collect();
        let mut hits = Vec::new();
        for entry in mru {
            if let Some((tier, base_score, ranges)) = score_entry(&entry.query, &needle) {
                let score = base_score
                    + i64::from(entry.use_count.min(50)) * 5
                    + (entry.recency_tick as i64);
                let spans = split_highlighted_spans(&entry.query, &ranges);
                hits.push(HistorySearchHit {
                    entry,
                    tier,
                    score,
                    match_ranges: ranges,
                    spans,
                });
            }
        }
        hits.sort_by(|a, b| {
            b.tier
                .cmp(&a.tier)
                .then_with(|| b.score.cmp(&a.score))
                .then_with(|| b.entry.recency_tick.cmp(&a.entry.recency_tick))
        });
        hits.truncate(limit);
        hits
    }
}
