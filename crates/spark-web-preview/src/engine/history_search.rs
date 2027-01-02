//! Fuzzy `Ctrl+R` reverse-search scorer and UTF-8 char-boundary span splitter.

use super::history::QueryHistoryEntry;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum HistoryMatchTier {
    Mru = 0,
    Subsequence = 1,
    Substring = 2,
    WordBoundary = 3,
    Prefix = 4,
}

impl HistoryMatchTier {
    pub fn badge(self) -> &'static str {
        match self {
            Self::Mru => "MRU",
            Self::Prefix => "Prefix",
            Self::WordBoundary => "Word",
            Self::Substring => "Substr",
            Self::Subsequence => "Fuzzy",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HighlightedSpans {
    pub s0: String,
    pub m0: String,
    pub s1: String,
    pub m1: String,
    pub s2: String,
    pub m2: String,
    pub s3: String,
    pub m3: String,
    pub s4: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HistorySearchHit {
    pub entry: QueryHistoryEntry,
    pub tier: HistoryMatchTier,
    pub score: i64,
    pub match_ranges: Vec<(usize, usize)>,
    pub spans: HighlightedSpans,
}

pub(super) type ScoredHistoryMatch = (HistoryMatchTier, i64, Vec<(usize, usize)>);

pub(super) fn score_entry(haystack: &str, needle: &[char]) -> Option<ScoredHistoryMatch> {
    let mut folded = Vec::with_capacity(haystack.len());
    for (start, ch) in haystack.char_indices() {
        let end = start + ch.len_utf8();
        for low in ch.to_lowercase() {
            folded.push((low, start, end));
        }
    }
    if folded.len() < needle.len() {
        return None;
    }
    let matches_at = |pos: usize| {
        folded[pos..pos + needle.len()]
            .iter()
            .zip(needle)
            .all(|((c, _, _), t)| c == t)
    };
    let is_boundary = |pos: usize| {
        pos == 0 || {
            let prev = folded[pos - 1].0;
            prev.is_whitespace() || matches!(prev, '/' | '-' | '_' | '.' | '#' | '@')
        }
    };
    if matches_at(0) {
        let r = merge_ranges(folded[..needle.len()].iter().map(|&(_, s, e)| (s, e)));
        return Some((HistoryMatchTier::Prefix, 4_000 - (folded.len() as i64), r));
    }
    let mut best_sub: Option<(bool, usize)> = None;
    for start in 1..=(folded.len() - needle.len()) {
        if matches_at(start) {
            let b = is_boundary(start);
            if best_sub.is_none_or(|(prev_b, _)| b && !prev_b) {
                best_sub = Some((b, start));
                if b {
                    break;
                }
            }
        }
    }
    if let Some((b, start)) = best_sub {
        let r = merge_ranges(
            folded[start..start + needle.len()]
                .iter()
                .map(|&(_, s, e)| (s, e)),
        );
        let tier = if b {
            HistoryMatchTier::WordBoundary
        } else {
            HistoryMatchTier::Substring
        };
        let base = if b { 3_000 } else { 2_000 };
        return Some((tier, base - (start as i64) * 4, r));
    }
    let mut pos = 0usize;
    let mut score = 1_000i64;
    let mut ranges = Vec::with_capacity(needle.len());
    for &target in needle {
        let found = (pos..folded.len()).find(|&i| folded[i].0 == target)?;
        if pos > 0 && found == pos {
            score += 8;
        } else {
            score -= ((found - pos) as i64) * 2;
        }
        ranges.push((folded[found].1, folded[found].2));
        pos = found + 1;
    }
    Some((HistoryMatchTier::Subsequence, score, merge_ranges(ranges)))
}

fn merge_ranges(iter: impl IntoIterator<Item = (usize, usize)>) -> Vec<(usize, usize)> {
    let mut out: Vec<(usize, usize)> = Vec::new();
    for (s, e) in iter {
        if let Some(last) = out.last_mut()
            && s <= last.1
        {
            last.1 = last.1.max(e);
        } else {
            out.push((s, e));
        }
    }
    out
}

pub fn split_highlighted_spans(text: &str, raw_ranges: &[(usize, usize)]) -> HighlightedSpans {
    let mut ranges = raw_ranges.to_vec();
    while ranges.len() > 4 {
        let mut best_idx = 0usize;
        let mut best_gap = usize::MAX;
        for idx in 0..(ranges.len() - 1) {
            let gap = ranges[idx + 1].0.saturating_sub(ranges[idx].1);
            if gap < best_gap {
                best_gap = gap;
                best_idx = idx;
            }
        }
        let merged_end = ranges[best_idx + 1].1;
        ranges[best_idx].1 = merged_end;
        ranges.remove(best_idx + 1);
    }

    let mut plains = [
        String::new(),
        String::new(),
        String::new(),
        String::new(),
        String::new(),
    ];
    let mut matches = [String::new(), String::new(), String::new(), String::new()];
    let mut cursor = 0usize;
    for (slot, &(start, end)) in ranges.iter().enumerate() {
        let s = start.clamp(cursor, text.len());
        let e = end.clamp(s, text.len());
        if let Some(p) = text.get(cursor..s) {
            plains[slot].push_str(p);
        }
        if let Some(m) = text.get(s..e) {
            matches[slot].push_str(m);
        }
        cursor = e;
    }
    let tail_slot = ranges.len().min(4);
    if let Some(rest) = text.get(cursor..) {
        plains[tail_slot].push_str(rest);
    }
    let [s0, s1, s2, s3, s4] = plains;
    let [m0, m1, m2, m3] = matches;
    HighlightedSpans {
        s0,
        m0,
        s1,
        m1,
        s2,
        m2,
        s3,
        m3,
        s4,
    }
}
