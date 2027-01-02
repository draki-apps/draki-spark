//! Fuzzy reverse-search (`Ctrl+R`) with UTF-8-safe highlight byte spans.

use std::cmp::Ordering;

use super::search_score::{
    fill_folded_index, materialize_ascii_ranges, materialize_ranges, score_ascii, score_folded,
};
use super::store::{QueryHistoryEntry, QueryHistoryStore};

const STACK_NEEDLE_CAP: usize = 64;
const BOUNDED_TOP_K_MAX: usize = 64;

/// Rank tier used by [`search_history`] for deterministic ordering.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum HistoryMatchKind {
    Subsequence = 1,
    Substring = 2,
    WordBoundary = 3,
    Prefix = 4,
}

/// One scored result returned by [`search_history`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistorySearchHit {
    pub entry: QueryHistoryEntry,
    pub score: i64,
    pub match_kind: HistoryMatchKind,
    /// Non-overlapping, sorted UTF-8 byte ranges `(start, end)` within `entry.query`.
    pub match_ranges: Vec<(usize, usize)>,
}

#[derive(Clone, Copy)]
struct ScoredCandidate {
    idx: usize,
    match_kind: HistoryMatchKind,
    score: i64,
    match_start: usize,
}

/// Searches `store` in Atuin/`Ctrl+R` style, returning up to `limit` hits.
///
/// - An empty/whitespace query returns the MRU list (`recent(limit)`).
/// - A non-empty query ranks `prefix > word-boundary substring > substring > ordered subsequence`,
///   breaking ties by `use_count` and recency (`last_used_ms DESC, id DESC`).
/// - Scans the borrowed `Arc` snapshot in place (zero-alloc ASCII byte fast path + lazily
///   allocated reusable Unicode folding buffer) and clones only the top `limit` matching entries.
/// - All returned `match_ranges` lie strictly on valid UTF-8 char boundaries in `entry.query`.
pub fn search_history(
    store: &QueryHistoryStore,
    query: &str,
    limit: usize,
) -> Vec<HistorySearchHit> {
    if limit == 0 {
        return Vec::new();
    }
    let trimmed = query.trim();
    let entries = store.snapshot_arc();
    if trimmed.is_empty() {
        return entries
            .iter()
            .take(limit)
            .cloned()
            .map(|entry| HistorySearchHit {
                entry,
                score: 0,
                match_kind: HistoryMatchKind::Prefix,
                match_ranges: Vec::new(),
            })
            .collect();
    }

    let mut stack_needle = ['\0'; STACK_NEEDLE_CAP];
    let mut stack_ascii = [0u8; STACK_NEEDLE_CAP];
    let mut stack_len = 0usize;
    let mut heap_needle: Option<Vec<char>> = None;
    let needle_is_ascii = trimmed.is_ascii() && trimmed.len() <= STACK_NEEDLE_CAP;
    if needle_is_ascii {
        for (i, b) in trimmed.bytes().enumerate() {
            let lower = b.to_ascii_lowercase();
            stack_ascii[i] = lower;
            stack_needle[i] = lower as char;
        }
        stack_len = trimmed.len();
    } else {
        for ch in trimmed.chars().flat_map(char::to_lowercase) {
            if let Some(vec) = heap_needle.as_mut() {
                vec.push(ch);
            } else if stack_len < STACK_NEEDLE_CAP {
                stack_needle[stack_len] = ch;
                stack_len += 1;
            } else {
                let mut vec = Vec::with_capacity(STACK_NEEDLE_CAP * 2);
                vec.extend_from_slice(&stack_needle);
                vec.push(ch);
                heap_needle = Some(vec);
            }
        }
    }
    let needle: &[char] = match heap_needle.as_deref() {
        Some(slice) => slice,
        None => &stack_needle[..stack_len],
    };
    let ascii_needle: Option<&[u8]> = needle_is_ascii.then(|| &stack_ascii[..stack_len]);

    let cmp = |left: &ScoredCandidate, right: &ScoredCandidate| -> Ordering {
        let le = &entries[left.idx];
        let re = &entries[right.idx];
        right
            .match_kind
            .cmp(&left.match_kind)
            .then_with(|| right.score.cmp(&left.score))
            .then_with(|| re.last_used_ms.cmp(&le.last_used_ms))
            .then_with(|| re.id.cmp(&le.id))
    };

    let mut folded: Vec<(char, usize, usize)> = Vec::new();
    let use_bounded = limit <= BOUNDED_TOP_K_MAX;
    let init_cap = if use_bounded {
        limit.min(entries.len())
    } else {
        entries.len()
    };
    let mut candidates: Vec<ScoredCandidate> = Vec::with_capacity(init_cap);
    let mut worst_pos = 0usize;

    for (idx, entry) in entries.iter().enumerate() {
        let scored = if let Some(n_bytes) = ascii_needle
            && entry.query.is_ascii()
        {
            score_ascii(entry.query.as_bytes(), n_bytes)
        } else {
            fill_folded_index(&entry.query, &mut folded);
            score_folded(&folded, needle)
        };
        let Some((match_kind, match_score, match_start)) = scored else {
            continue;
        };
        let freq_bonus = i64::from(entry.use_count.min(100)) * 4;
        let cand = ScoredCandidate {
            idx,
            match_kind,
            score: match_score + freq_bonus,
            match_start,
        };
        if use_bounded {
            if candidates.len() < limit {
                candidates.push(cand);
                if candidates.len() == limit {
                    worst_pos = find_worst_index(&candidates, &cmp);
                }
            } else if cmp(&cand, &candidates[worst_pos]).is_lt() {
                candidates[worst_pos] = cand;
                worst_pos = find_worst_index(&candidates, &cmp);
            }
        } else {
            candidates.push(cand);
        }
    }

    if !use_bounded && candidates.len() > limit {
        candidates.select_nth_unstable_by(limit, cmp);
        candidates.truncate(limit);
    }
    candidates.sort_unstable_by(cmp);

    let mut hits = Vec::with_capacity(candidates.len());
    for cand in candidates {
        let entry = &entries[cand.idx];
        let match_ranges = if let Some(n_bytes) = ascii_needle
            && entry.query.is_ascii()
        {
            materialize_ascii_ranges(
                entry.query.as_bytes(),
                n_bytes,
                cand.match_kind,
                cand.match_start,
            )
        } else {
            fill_folded_index(&entry.query, &mut folded);
            materialize_ranges(&folded, needle, cand.match_kind, cand.match_start)
        };
        hits.push(HistorySearchHit {
            entry: entry.clone(),
            score: cand.score,
            match_kind: cand.match_kind,
            match_ranges,
        });
    }
    hits
}

fn find_worst_index(
    candidates: &[ScoredCandidate],
    cmp: &impl Fn(&ScoredCandidate, &ScoredCandidate) -> Ordering,
) -> usize {
    let mut worst = 0usize;
    for idx in 1..candidates.len() {
        if cmp(&candidates[idx], &candidates[worst]).is_gt() {
            worst = idx;
        }
    }
    worst
}
