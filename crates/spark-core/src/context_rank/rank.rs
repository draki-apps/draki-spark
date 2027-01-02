use std::cmp::Ordering;
use std::collections::HashMap;

use crate::model::SearchItem;

const LATCH_BOOST: i64 = 5_000;
const EXACT_TITLE_BOOST: i64 = 3_200;
const PREFIX_TITLE_BOOST: i64 = 1_800;
const USAGE_BOOST_CAP: i64 = 1_200;
const USAGE_CAP_COUNT_THRESHOLD: u32 = 121;
const STACK_SORT_CAP: usize = 64;

/// Re-scores `items` in place and sorts them deterministically.
///
/// Boosts stack on the provider score:
/// - keyword latch (`latched_id`) adds `+5_000`
/// - exact title match adds `+3_200`; a prefix match adds `+1_800` (not both)
/// - usage adds `((count + 1).ln() * 250)` capped at `+1_200`
///
/// The cap keeps history from outranking an exact or prefix title hit on equal base scores,
/// and the latch boost stays above exact-plus-max-usage. Ties break by score descending,
/// then shorter title (in Unicode scalar values), then title lexicographically, then original
/// input position (strictly stable without merge-sort scratch allocations).
pub fn rank_items_smart(
    items: &mut [SearchItem],
    query: &str,
    latched_id: Option<&str>,
    usage_counts: &HashMap<String, u32>,
) {
    let trimmed_query = query.trim();
    let has_usage = !usage_counts.is_empty();
    for item in items.iter_mut() {
        let mut boost = title_boost(&item.title, trimmed_query);
        if latched_id == Some(item.id.as_str()) {
            boost = boost.saturating_add(LATCH_BOOST);
        }
        if has_usage && let Some(&count) = usage_counts.get(&item.id) {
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
fn cmp_item_indices(items: &[SearchItem], li: usize, ri: usize) -> Ordering {
    items[ri]
        .score
        .cmp(&items[li].score)
        .then_with(|| title_char_len(&items[li].title).cmp(&title_char_len(&items[ri].title)))
        .then_with(|| items[li].title.cmp(&items[ri].title))
        .then_with(|| li.cmp(&ri))
}

fn apply_index_permutation(items: &mut [SearchItem], order: &mut [usize]) {
    for start in 0..items.len() {
        let mut dst = start;
        loop {
            let src = order[dst];
            order[dst] = dst;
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
        let mut stack_order = [0_usize; STACK_SORT_CAP];
        for (slot, idx) in stack_order[..len].iter_mut().zip(0..len) {
            *slot = idx;
        }
        stack_order[..len].sort_unstable_by(|&li, &ri| cmp_item_indices(items, li, ri));
        apply_index_permutation(items, &mut stack_order[..len]);
    } else {
        let mut heap_order: Vec<usize> = (0..len).collect();
        heap_order.sort_unstable_by(|&li, &ri| cmp_item_indices(items, li, ri));
        apply_index_permutation(items, &mut heap_order);
    }
}

fn title_boost(title: &str, query: &str) -> i64 {
    if query.is_empty() {
        return 0;
    }
    let title = title.trim();
    if title.is_empty() {
        return 0;
    }
    if title.is_ascii() && query.is_ascii() {
        if title.len() < query.len() {
            return 0;
        }
        if title.eq_ignore_ascii_case(query) {
            return EXACT_TITLE_BOOST;
        }
        if title.as_bytes()[..query.len()].eq_ignore_ascii_case(query.as_bytes()) {
            return PREFIX_TITLE_BOOST;
        }
        return 0;
    }
    unicode_title_boost(title, query)
}

/// Zero-allocation Unicode case-folding exact & char-boundary prefix matcher.
fn unicode_title_boost(title: &str, query: &str) -> i64 {
    let mut query_lower = query.chars().flat_map(char::to_lowercase);
    let mut title_chars = title.chars();
    loop {
        let Some(t_ch) = title_chars.next() else {
            return if query_lower.next().is_none() {
                EXACT_TITLE_BOOST
            } else {
                0
            };
        };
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
}

fn bounded_usage_boost(count: u32) -> i64 {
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
mod tests {
    use std::collections::HashMap;

    use super::{
        EXACT_TITLE_BOOST, LATCH_BOOST, PREFIX_TITLE_BOOST, USAGE_BOOST_CAP, bounded_usage_boost,
        rank_items_smart, title_boost,
    };
    use crate::model::{ItemAction, ItemKind, SearchItem};

    fn ranked_item(id: &str, title: &str, score: i64) -> SearchItem {
        SearchItem {
            id: id.to_string(),
            title: title.to_string(),
            subtitle: String::new(),
            kind: ItemKind::SystemCommand,
            icon_key: "test".to_string(),
            path: None,
            preview_text: None,
            badge: None,
            autocomplete: None,
            score,
            primary_action: ItemAction::CompleteQuery {
                query: String::new(),
            },
            secondary_actions: Vec::new(),
            control: None,
        }
    }

    #[test]
    fn smart_rank_caps_usage_and_prefers_latch_then_exact_title() {
        let mut counts = HashMap::new();
        counts.insert("popular-prefix".to_string(), u32::MAX);
        counts.insert("popular-exact".to_string(), 10);
        counts.insert("zero-count".to_string(), 0);

        let mut items = vec![
            ranked_item("popular-prefix", "Calendar Export", 50),
            ranked_item("popular-exact", "Notes", 50),
            ranked_item("exact", "Calendar", 50),
            ranked_item("latched", "zzzz latched", 50),
            ranked_item("zero-count", "Other", 50),
        ];
        rank_items_smart(&mut items, " calendar ", Some("latched"), &counts);

        assert_eq!(items[0].id, "latched");
        assert_eq!(items[0].score, 50 + LATCH_BOOST);
        assert_eq!(items[1].id, "exact");
        assert_eq!(items[1].score, 50 + EXACT_TITLE_BOOST);
        assert_eq!(items[2].id, "popular-prefix");
        let prefix_usage = items[2].score - 50 - PREFIX_TITLE_BOOST;
        assert_eq!(prefix_usage, USAGE_BOOST_CAP);
        let expected_ten = ((f64::from(10) + 1.0).ln() * 250.0) as i64;
        assert!(expected_ten < USAGE_BOOST_CAP);
        assert_eq!(
            items
                .iter()
                .find(|item| item.id == "popular-exact")
                .expect("popular-exact")
                .score,
            50 + expected_ten
        );
        assert_eq!(
            items
                .iter()
                .find(|item| item.id == "zero-count")
                .expect("zero-count")
                .score,
            50
        );
        assert_eq!(bounded_usage_boost(0), 0);
        assert!(bounded_usage_boost(120) < USAGE_BOOST_CAP);
        assert_eq!(bounded_usage_boost(121), USAGE_BOOST_CAP);
    }

    #[test]
    fn smart_rank_prefix_beats_history_and_ties_break_stably_across_stack_and_heap_paths() {
        let mut counts = HashMap::new();
        counts.insert("old".to_string(), 100_000);
        let mut items = vec![
            ranked_item("old", "Something Else", 0),
            ranked_item("prefix", "Spark Notes", 0),
        ];
        rank_items_smart(&mut items, "spark", None, &counts);
        assert_eq!(items[0].id, "prefix");
        assert_eq!(items[0].score, PREFIX_TITLE_BOOST);
        assert_eq!(items[1].score, USAGE_BOOST_CAP);

        let mut tied = vec![
            ranked_item("1", "bb", 5),
            ranked_item("2", "aa", 5),
            ranked_item("3", "c", 5),
            ranked_item("4", "ddd", 5),
            ranked_item("5", "aa", 5),
        ];
        rank_items_smart(&mut tied, "", None, &HashMap::new());
        let order: Vec<_> = tied.iter().map(|item| item.id.as_str()).collect();
        assert_eq!(order, vec!["3", "2", "5", "1", "4"]);

        let mut large: Vec<SearchItem> = (0..80)
            .map(|idx| ranked_item(&format!("row-{idx}"), "重复标题", (idx % 3) as i64))
            .collect();
        rank_items_smart(&mut large, "", None, &HashMap::new());
        let top_band: Vec<_> = large
            .iter()
            .filter(|it| it.score == 2)
            .map(|it| it.id.as_str())
            .collect();
        assert_eq!(top_band[0], "row-2");
        assert_eq!(top_band[1], "row-5");
    }

    #[test]
    fn title_boost_handles_empty_cjk_unicode_case_folding_urls_and_extreme_scores() {
        assert_eq!(title_boost("", ""), 0);
        assert_eq!(title_boost("   ", "spark"), 0);
        assert_eq!(title_boost("日历", ""), 0);
        assert_eq!(title_boost("日历", "ab"), 0);
        assert_eq!(title_boost("日历", "日历导出"), 0);
        assert_eq!(title_boost("日历导出", "日历"), PREFIX_TITLE_BOOST);
        assert_eq!(title_boost("  日历  ", "日历"), EXACT_TITLE_BOOST);
        assert_eq!(title_boost("Éditeur Texte", "éditeur"), PREFIX_TITLE_BOOST);
        assert_eq!(title_boost("Éditeur", "éditeur"), EXACT_TITLE_BOOST);
        assert_eq!(title_boost("STRAẞE", "straße"), EXACT_TITLE_BOOST);
        assert_eq!(title_boost("Москва", "моск"), PREFIX_TITLE_BOOST);
        assert_eq!(title_boost("İzmir", "i\u{0307}zmir"), EXACT_TITLE_BOOST);
        assert_eq!(title_boost("İzmir", "i"), 0);
        assert_eq!(
            title_boost("file:///var/tmp/spark/readme", "FILE:///VAR/TMP"),
            PREFIX_TITLE_BOOST
        );
        assert_eq!(
            title_boost("/var/tmp/项目 文档/说明.md", "/var/tmp/项目 文档"),
            PREFIX_TITLE_BOOST
        );

        let mut extreme = vec![
            ranked_item("min", "", i64::MIN),
            ranked_item("max", "日", i64::MAX - 10),
            ranked_item("ascii2", "aa", 10),
            ranked_item("cjk1", "日", 10),
        ];
        rank_items_smart(&mut extreme, "日", Some("max"), &HashMap::new());
        assert_eq!(extreme[0].id, "max");
        assert_eq!(extreme[0].score, i64::MAX);
        assert_eq!(extreme[1].id, "cjk1");
        assert_eq!(extreme[2].id, "ascii2");
        assert_eq!(extreme[3].id, "min");
    }
}
