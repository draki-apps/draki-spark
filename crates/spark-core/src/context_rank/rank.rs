use std::cmp::Ordering;
use std::collections::HashMap;

use crate::model::SearchItem;

pub(super) const LATCH_BOOST: i64 = 5_000;
pub(super) const EXACT_TITLE_BOOST: i64 = 3_200;
pub(super) const PREFIX_TITLE_BOOST: i64 = 1_800;
pub(super) const USAGE_BOOST_CAP: i64 = 1_200;
const USAGE_CAP_COUNT_THRESHOLD: u32 = 121;
const STACK_SORT_CAP: usize = 256;
const STACK_FOLDED_QUERY_CAP: usize = 64;

#[derive(Clone, Copy)]
struct RankSlot {
    score: i64,
    index: usize,
}

enum PreparedQuery<'a> {
    Empty,
    Ascii(&'a [u8]),
    UnicodeSlice(&'a [char]),
    UnicodeLong(&'a str),
}

impl<'a> PreparedQuery<'a> {
    #[inline]
    fn prepare(raw_query: &'a str, scratch: &'a mut [char; STACK_FOLDED_QUERY_CAP]) -> Self {
        let trimmed = raw_query.trim();
        if trimmed.is_empty() {
            return Self::Empty;
        }
        if trimmed.is_ascii() {
            return Self::Ascii(trimmed.as_bytes());
        }
        let mut len = 0usize;
        for ch in trimmed.chars().flat_map(char::to_lowercase) {
            if len >= STACK_FOLDED_QUERY_CAP {
                return Self::UnicodeLong(trimmed);
            }
            scratch[len] = ch;
            len += 1;
        }
        Self::UnicodeSlice(&scratch[..len])
    }
}

/// Re-scores `items` in place and sorts them deterministically with zero heap allocations
/// for up to 256 items and pre-folded Unicode query buffers.
pub fn rank_items_smart(
    items: &mut [SearchItem],
    query: &str,
    latched_id: Option<&str>,
    usage_counts: &HashMap<String, u32>,
) {
    let mut query_scratch = ['\0'; STACK_FOLDED_QUERY_CAP];
    let prepared = PreparedQuery::prepare(query, &mut query_scratch);
    let has_usage = !usage_counts.is_empty();
    for item in items.iter_mut() {
        let mut boost = title_boost_prepared(&item.title, &prepared);
        if latched_id == Some(item.id.as_str()) {
            boost = boost.saturating_add(LATCH_BOOST);
        }
        if has_usage && let Some(&count) = usage_counts.get(item.id.as_str()) {
            boost = boost.saturating_add(bounded_usage_boost(count));
        }
        item.score = item.score.saturating_add(boost);
    }
    sort_ranked_items(items);
}

#[inline]
fn title_char_len(title: &str) -> usize {
    if title.is_ascii() {
        title.len()
    } else {
        title.chars().count()
    }
}

#[inline]
fn cmp_slots(items: &[SearchItem], left: RankSlot, right: RankSlot) -> Ordering {
    right
        .score
        .cmp(&left.score)
        .then_with(|| cmp_item_tiebreak(items, left.index, right.index))
}

#[inline]
fn cmp_item_indices(items: &[SearchItem], li: usize, ri: usize) -> Ordering {
    items[ri]
        .score
        .cmp(&items[li].score)
        .then_with(|| cmp_item_tiebreak(items, li, ri))
}

#[inline]
fn cmp_item_tiebreak(items: &[SearchItem], li: usize, ri: usize) -> Ordering {
    title_char_len(&items[li].title)
        .cmp(&title_char_len(&items[ri].title))
        .then_with(|| items[li].title.cmp(&items[ri].title))
        .then_with(|| li.cmp(&ri))
}

fn apply_slot_permutation(items: &mut [SearchItem], slots: &mut [RankSlot]) {
    for start in 0..items.len() {
        let mut dst = start;
        loop {
            let src = slots[dst].index;
            slots[dst].index = dst;
            if src == start {
                break;
            }
            items.swap(dst, src);
            dst = src;
        }
    }
}

pub(super) fn sort_ranked_items(items: &mut [SearchItem]) {
    let len = items.len();
    if len <= 1 || (0..len - 1).all(|idx| cmp_item_indices(items, idx, idx + 1).is_le()) {
        return;
    }
    if len <= STACK_SORT_CAP {
        let mut stack_slots = [RankSlot { score: 0, index: 0 }; STACK_SORT_CAP];
        for (idx, slot) in stack_slots[..len].iter_mut().enumerate() {
            *slot = RankSlot {
                score: items[idx].score,
                index: idx,
            };
        }
        stack_slots[..len].sort_unstable_by(|&l, &r| cmp_slots(items, l, r));
        apply_slot_permutation(items, &mut stack_slots[..len]);
    } else {
        let mut heap_slots: Vec<RankSlot> = items
            .iter()
            .enumerate()
            .map(|(index, item)| RankSlot {
                score: item.score,
                index,
            })
            .collect();
        heap_slots.sort_unstable_by(|&l, &r| cmp_slots(items, l, r));
        apply_slot_permutation(items, &mut heap_slots);
    }
}

#[cfg(test)]
pub(super) fn title_boost(title: &str, query: &str) -> i64 {
    let mut scratch = ['\0'; STACK_FOLDED_QUERY_CAP];
    let prepared = PreparedQuery::prepare(query, &mut scratch);
    title_boost_prepared(title, &prepared)
}

#[inline]
fn title_boost_prepared(raw_title: &str, query: &PreparedQuery<'_>) -> i64 {
    if matches!(query, PreparedQuery::Empty) {
        return 0;
    }
    let title = raw_title.trim();
    if title.is_empty() {
        return 0;
    }
    match query {
        PreparedQuery::Empty => 0,
        PreparedQuery::Ascii(q_bytes) => {
            if title.is_ascii() {
                if title.len() < q_bytes.len() {
                    return 0;
                }
                if title.as_bytes().eq_ignore_ascii_case(q_bytes) {
                    return EXACT_TITLE_BOOST;
                }
                if title.as_bytes()[..q_bytes.len()].eq_ignore_ascii_case(q_bytes) {
                    return PREFIX_TITLE_BOOST;
                }
                0
            } else {
                unicode_title_boost_iter(
                    title,
                    q_bytes.iter().map(|&b| char::from(b.to_ascii_lowercase())),
                )
            }
        }
        PreparedQuery::UnicodeSlice(folded) => unicode_title_boost_slice(title, folded),
        PreparedQuery::UnicodeLong(q_str) => {
            unicode_title_boost_iter(title, q_str.chars().flat_map(char::to_lowercase))
        }
    }
}

/// Zero-allocation pre-folded Unicode case-folding exact & char-boundary prefix matcher.
#[inline]
fn unicode_title_boost_slice(title: &str, query_folded: &[char]) -> i64 {
    let mut q_pos = 0usize;
    let q_len = query_folded.len();
    for t_ch in title.chars() {
        let mut t_lower = t_ch.to_lowercase();
        let Some(first_t) = t_lower.next() else {
            continue;
        };
        if q_pos == q_len {
            return PREFIX_TITLE_BOOST;
        }
        if first_t != query_folded[q_pos] {
            return 0;
        }
        q_pos += 1;
        for rest_t in t_lower {
            if query_folded.get(q_pos) != Some(&rest_t) {
                return 0;
            }
            q_pos += 1;
        }
    }
    if q_pos == q_len { EXACT_TITLE_BOOST } else { 0 }
}

fn unicode_title_boost_iter<I>(title: &str, mut query_lower: I) -> i64
where
    I: Iterator<Item = char>,
{
    for t_ch in title.chars() {
        let mut t_lower = t_ch.to_lowercase();
        let Some(first_t) = t_lower.next() else {
            continue;
        };
        let Some(first_q) = query_lower.next() else {
            return PREFIX_TITLE_BOOST;
        };
        if first_t != first_q {
            return 0;
        }
        for rest_t in t_lower {
            if query_lower.next() != Some(rest_t) {
                return 0;
            }
        }
    }
    if query_lower.next().is_none() {
        EXACT_TITLE_BOOST
    } else {
        0
    }
}

pub(super) fn bounded_usage_boost(count: u32) -> i64 {
    if count == 0 {
        return 0;
    }
    if count >= USAGE_CAP_COUNT_THRESHOLD {
        return USAGE_BOOST_CAP;
    }
    let raw = ((f64::from(count) + 1.0).ln() * 250.0) as i64;
    raw.clamp(0, USAGE_BOOST_CAP)
}

#[cfg(test)]
#[path = "rank_tests.rs"]
mod tests;
