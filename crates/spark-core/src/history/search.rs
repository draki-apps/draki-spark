//! Fuzzy reverse-search (`Ctrl+R`) with UTF-8-safe highlight byte spans.

use super::store::{QueryHistoryEntry, QueryHistoryStore};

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

/// Searches `store` in Atuin/`Ctrl+R` style, returning up to `limit` hits.
///
/// - An empty/whitespace query returns the MRU list (`recent(limit)`).
/// - A non-empty query ranks `prefix > word-boundary substring > substring > ordered subsequence`,
///   breaking ties by `use_count` and recency (`last_used_ms DESC, id DESC`).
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
    if trimmed.is_empty() {
        return store
            .recent(limit)
            .into_iter()
            .map(|entry| HistorySearchHit {
                entry,
                score: 0,
                match_kind: HistoryMatchKind::Prefix,
                match_ranges: Vec::new(),
            })
            .collect();
    }

    let needle_chars: Vec<char> = trimmed.chars().flat_map(|c| c.to_lowercase()).collect();
    let entries = store.snapshot();
    let mut hits = Vec::new();

    for entry in entries {
        if let Some((match_kind, match_score, match_ranges)) =
            score_query(&entry.query, &needle_chars)
        {
            let freq_bonus = i64::from(entry.use_count.min(100)) * 4;
            let score = match_score + freq_bonus;
            hits.push(HistorySearchHit {
                entry,
                score,
                match_kind,
                match_ranges,
            });
        }
    }

    hits.sort_by(|left, right| {
        right
            .match_kind
            .cmp(&left.match_kind)
            .then_with(|| right.score.cmp(&left.score))
            .then_with(|| right.entry.last_used_ms.cmp(&left.entry.last_used_ms))
            .then_with(|| right.entry.id.cmp(&left.entry.id))
    });
    hits.truncate(limit);
    hits
}

/// Maps each lowercased char in `haystack` back to its `(byte_start, byte_end)` in the original string.
fn folded_index(haystack: &str) -> Vec<(char, usize, usize)> {
    let mut out = Vec::with_capacity(haystack.len());
    for (start, ch) in haystack.char_indices() {
        let end = start + ch.len_utf8();
        for lower in ch.to_lowercase() {
            out.push((lower, start, end));
        }
    }
    out
}

type MatchOutcome = (HistoryMatchKind, i64, Vec<(usize, usize)>);

fn score_query(haystack: &str, needle: &[char]) -> Option<MatchOutcome> {
    if needle.is_empty() {
        return Some((HistoryMatchKind::Prefix, 0, Vec::new()));
    }
    let folded = folded_index(haystack);
    if folded.len() < needle.len() {
        return None;
    }

    // 1. Exact prefix match.
    if matches_at(&folded, 0, needle) {
        let range = merge_ranges(folded[..needle.len()].iter().map(|&(_, s, e)| (s, e)));
        let len_penalty = (folded.len() - needle.len()).min(200) as i64;
        return Some((HistoryMatchKind::Prefix, 4_000 - len_penalty, range));
    }

    // 2. Contiguous substring (preferring word boundaries).
    let mut best_sub: Option<(bool, usize)> = None;
    let max_start = folded.len() - needle.len();
    for start in 1..=max_start {
        if matches_at(&folded, start, needle) {
            let at_boundary = is_word_boundary(&folded, start);
            match best_sub {
                None => best_sub = Some((at_boundary, start)),
                Some((prev_boundary, _)) if at_boundary && !prev_boundary => {
                    best_sub = Some((true, start));
                    break;
                }
                _ => {}
            }
        }
    }
    if let Some((at_boundary, start)) = best_sub {
        let range = merge_ranges(
            folded[start..start + needle.len()]
                .iter()
                .map(|&(_, s, e)| (s, e)),
        );
        let pos_penalty = start.min(200) as i64;
        let len_penalty = (folded.len() - needle.len()).min(200) as i64;
        let (kind, base) = if at_boundary {
            (HistoryMatchKind::WordBoundary, 3_000)
        } else {
            (HistoryMatchKind::Substring, 2_000)
        };
        return Some((kind, base - pos_penalty - len_penalty, range));
    }

    // 3. Ordered subsequence match.
    let mut ranges = Vec::with_capacity(needle.len());
    let mut pos = 0usize;
    let mut score = 1_000i64;
    let mut last_idx: Option<usize> = None;

    for &target in needle {
        let mut found = None;
        while pos < folded.len() {
            if folded[pos].0 == target {
                found = Some(pos);
                pos += 1;
                break;
            }
            pos += 1;
        }
        let idx = found?;
        if let Some(prev) = last_idx {
            let gap = idx.saturating_sub(prev + 1);
            score -= (gap as i64) * 3;
            if gap == 0 {
                score += 6;
            }
        } else if is_word_boundary(&folded, idx) {
            score += 12;
        }
        last_idx = Some(idx);
        ranges.push((folded[idx].1, folded[idx].2));
    }
    Some((HistoryMatchKind::Subsequence, score, merge_ranges(ranges)))
}

fn matches_at(folded: &[(char, usize, usize)], start: usize, needle: &[char]) -> bool {
    folded[start..start + needle.len()]
        .iter()
        .zip(needle.iter())
        .all(|((ch, _, _), target)| ch == target)
}

fn is_word_boundary(folded: &[(char, usize, usize)], idx: usize) -> bool {
    if idx == 0 {
        return true;
    }
    let prev = folded[idx - 1].0;
    prev.is_whitespace() || matches!(prev, '/' | '\\' | '-' | '_' | '.' | ':' | '(' | '[')
}

fn merge_ranges(iter: impl IntoIterator<Item = (usize, usize)>) -> Vec<(usize, usize)> {
    let mut merged: Vec<(usize, usize)> = Vec::new();
    for (start, end) in iter {
        if let Some(last) = merged.last_mut()
            && start <= last.1
        {
            last.1 = last.1.max(end);
            continue;
        }
        merged.push((start, end));
    }
    merged
}
