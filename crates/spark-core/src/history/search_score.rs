//! Zero-allocation ASCII and scratch-buffered Unicode scoring & range materialization
//! for [`super::search::search_history`].

use super::search::HistoryMatchKind;

pub(super) fn score_ascii(hay: &[u8], needle: &[u8]) -> Option<(HistoryMatchKind, i64, usize)> {
    if needle.is_empty() {
        return Some((HistoryMatchKind::Prefix, 0, 0));
    }
    if hay.len() < needle.len() {
        return None;
    }
    if hay[..needle.len()].eq_ignore_ascii_case(needle) {
        let len_penalty = (hay.len() - needle.len()).min(200) as i64;
        return Some((HistoryMatchKind::Prefix, 4_000 - len_penalty, 0));
    }
    let mut best_sub: Option<(bool, usize)> = None;
    for start in 1..=(hay.len() - needle.len()) {
        if hay[start..start + needle.len()].eq_ignore_ascii_case(needle) {
            let at_boundary = is_ascii_boundary(hay, start);
            match best_sub {
                None => best_sub = Some((at_boundary, start)),
                Some((prev_b, _)) if at_boundary && !prev_b => {
                    best_sub = Some((true, start));
                    break;
                }
                _ => {}
            }
        }
    }
    if let Some((at_boundary, start)) = best_sub {
        let pos_penalty = start.min(200) as i64;
        let len_penalty = (hay.len() - needle.len()).min(200) as i64;
        let (kind, base) = if at_boundary {
            (HistoryMatchKind::WordBoundary, 3_000)
        } else {
            (HistoryMatchKind::Substring, 2_000)
        };
        return Some((kind, base - pos_penalty - len_penalty, start));
    }
    let mut pos = 0usize;
    let mut score = 1_000i64;
    let mut last_idx: Option<usize> = None;
    for &target in needle {
        let mut found = None;
        while pos < hay.len() {
            if hay[pos].to_ascii_lowercase() == target {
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
        } else if is_ascii_boundary(hay, idx) {
            score += 12;
        }
        last_idx = Some(idx);
    }
    Some((HistoryMatchKind::Subsequence, score, 0))
}

pub(super) fn materialize_ascii_ranges(
    hay: &[u8],
    needle: &[u8],
    kind: HistoryMatchKind,
    start: usize,
) -> Vec<(usize, usize)> {
    if needle.is_empty() {
        return Vec::new();
    }
    match kind {
        HistoryMatchKind::Prefix | HistoryMatchKind::WordBoundary | HistoryMatchKind::Substring => {
            vec![(start, start + needle.len())]
        }
        HistoryMatchKind::Subsequence => {
            let mut merged = Vec::with_capacity(needle.len());
            let mut pos = 0usize;
            for &target in needle {
                while pos < hay.len() {
                    if hay[pos].to_ascii_lowercase() == target {
                        push_merged_range(&mut merged, pos, pos + 1);
                        pos += 1;
                        break;
                    }
                    pos += 1;
                }
            }
            merged
        }
    }
}

fn is_ascii_boundary(hay: &[u8], idx: usize) -> bool {
    idx == 0
        || hay[idx - 1].is_ascii_whitespace()
        || matches!(
            hay[idx - 1],
            b'/' | b'\\' | b'-' | b'_' | b'.' | b':' | b'(' | b'['
        )
}

pub(super) fn fill_folded_index(haystack: &str, out: &mut Vec<(char, usize, usize)>) {
    out.clear();
    out.reserve(haystack.len());
    for (start, ch) in haystack.char_indices() {
        let end = start + ch.len_utf8();
        if ch.is_ascii() {
            out.push((ch.to_ascii_lowercase(), start, end));
        } else {
            for lower in ch.to_lowercase() {
                out.push((lower, start, end));
            }
        }
    }
}

pub(super) fn score_folded(
    folded: &[(char, usize, usize)],
    needle: &[char],
) -> Option<(HistoryMatchKind, i64, usize)> {
    if needle.is_empty() {
        return Some((HistoryMatchKind::Prefix, 0, 0));
    }
    if folded.len() < needle.len() {
        return None;
    }
    if matches_at(folded, 0, needle) {
        let len_penalty = (folded.len() - needle.len()).min(200) as i64;
        return Some((HistoryMatchKind::Prefix, 4_000 - len_penalty, 0));
    }
    let mut best_sub: Option<(bool, usize)> = None;
    for start in 1..=(folded.len() - needle.len()) {
        if matches_at(folded, start, needle) {
            let at_boundary = is_word_boundary(folded, start);
            match best_sub {
                None => best_sub = Some((at_boundary, start)),
                Some((prev_b, _)) if at_boundary && !prev_b => {
                    best_sub = Some((true, start));
                    break;
                }
                _ => {}
            }
        }
    }
    if let Some((at_boundary, start)) = best_sub {
        let pos_penalty = start.min(200) as i64;
        let len_penalty = (folded.len() - needle.len()).min(200) as i64;
        let (kind, base) = if at_boundary {
            (HistoryMatchKind::WordBoundary, 3_000)
        } else {
            (HistoryMatchKind::Substring, 2_000)
        };
        return Some((kind, base - pos_penalty - len_penalty, start));
    }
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
        } else if is_word_boundary(folded, idx) {
            score += 12;
        }
        last_idx = Some(idx);
    }
    Some((HistoryMatchKind::Subsequence, score, 0))
}

pub(super) fn materialize_ranges(
    folded: &[(char, usize, usize)],
    needle: &[char],
    kind: HistoryMatchKind,
    start: usize,
) -> Vec<(usize, usize)> {
    if needle.is_empty() {
        return Vec::new();
    }
    match kind {
        HistoryMatchKind::Prefix | HistoryMatchKind::WordBoundary | HistoryMatchKind::Substring => {
            let mut merged = Vec::with_capacity(1);
            for &(_, s, e) in &folded[start..start + needle.len()] {
                push_merged_range(&mut merged, s, e);
            }
            merged
        }
        HistoryMatchKind::Subsequence => {
            let mut merged = Vec::with_capacity(needle.len());
            let mut pos = 0usize;
            for &target in needle {
                while pos < folded.len() {
                    if folded[pos].0 == target {
                        push_merged_range(&mut merged, folded[pos].1, folded[pos].2);
                        pos += 1;
                        break;
                    }
                    pos += 1;
                }
            }
            merged
        }
    }
}

fn matches_at(folded: &[(char, usize, usize)], start: usize, needle: &[char]) -> bool {
    folded[start..start + needle.len()]
        .iter()
        .zip(needle.iter())
        .all(|((ch, _, _), target)| ch == target)
}

fn is_word_boundary(folded: &[(char, usize, usize)], idx: usize) -> bool {
    idx == 0
        || folded[idx - 1].0.is_whitespace()
        || matches!(
            folded[idx - 1].0,
            '/' | '\\' | '-' | '_' | '.' | ':' | '(' | '['
        )
}

fn push_merged_range(merged: &mut Vec<(usize, usize)>, start: usize, end: usize) {
    if let Some(last) = merged.last_mut()
        && start <= last.1
    {
        last.1 = last.1.max(end);
        return;
    }
    merged.push((start, end));
}
