use std::collections::HashMap;

use crate::model::SearchItem;

const LATCH_BOOST: i64 = 5_000;
const EXACT_TITLE_BOOST: i64 = 3_200;
const PREFIX_TITLE_BOOST: i64 = 1_800;
const USAGE_BOOST_CAP: i64 = 1_200;

/// Re-scores `items` in place and sorts them deterministically.
///
/// Boosts stack on the provider score:
/// - keyword latch (`latched_id`) adds `+5_000`
/// - exact title match adds `+3_200`; a prefix match adds `+1_800` (not both)
/// - usage adds `((count + 1).ln() * 250)` capped at `+1_200`
///
/// The cap keeps history from outranking an exact or prefix title hit on equal base scores,
/// and the latch boost stays above exact-plus-max-usage. Ties break by score descending,
/// then shorter title, then title lexicographically. The sort is stable.
pub fn rank_items_smart(
    items: &mut [SearchItem],
    query: &str,
    latched_id: Option<&str>,
    usage_counts: &HashMap<String, u32>,
) {
    let trimmed_query = query.trim();
    for item in items.iter_mut() {
        let mut boost = title_boost(&item.title, trimmed_query);
        if latched_id == Some(item.id.as_str()) {
            boost = boost.saturating_add(LATCH_BOOST);
        }
        if let Some(count) = usage_counts.get(&item.id) {
            boost = boost.saturating_add(bounded_usage_boost(*count));
        }
        item.score = item.score.saturating_add(boost);
    }
    sort_ranked_items(items);
}

pub(super) fn sort_ranked_items(items: &mut [SearchItem]) {
    if items.len() <= 1 {
        return;
    }
    let mut order: Vec<(usize, usize)> = items
        .iter()
        .enumerate()
        .map(|(idx, item)| (idx, item.title.chars().count()))
        .collect();
    order.sort_by(|&(li, lc), &(ri, rc)| {
        items[ri]
            .score
            .cmp(&items[li].score)
            .then_with(|| lc.cmp(&rc))
            .then_with(|| items[li].title.cmp(&items[ri].title))
    });
    for start in 0..items.len() {
        let mut dst = start;
        loop {
            let src = order[dst].0;
            order[dst].0 = dst;
            if src == start {
                break;
            }
            items.swap(dst, src);
            dst = src;
        }
    }
}

fn title_boost(title: &str, query: &str) -> i64 {
    if query.is_empty() {
        return 0;
    }
    let title = title.trim();
    if title.eq_ignore_ascii_case(query) {
        EXACT_TITLE_BOOST
    } else if title
        .as_bytes()
        .get(..query.len())
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case(query.as_bytes()))
    {
        PREFIX_TITLE_BOOST
    } else {
        0
    }
}

fn bounded_usage_boost(count: u32) -> i64 {
    let raw = ((f64::from(count) + 1.0).ln() * 250.0) as i64;
    raw.clamp(0, USAGE_BOOST_CAP)
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::{
        EXACT_TITLE_BOOST, LATCH_BOOST, PREFIX_TITLE_BOOST, USAGE_BOOST_CAP, rank_items_smart,
        title_boost,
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

        let mut items = vec![
            ranked_item("popular-prefix", "Calendar Export", 50),
            ranked_item("popular-exact", "Notes", 50),
            ranked_item("exact", "Calendar", 50),
            ranked_item("latched", "zzzz latched", 50),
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
                .unwrap()
                .score,
            50 + expected_ten
        );
        assert!(items[1].score > items[2].score);
        assert!(items[0].score > items[1].score);
    }

    #[test]
    fn smart_rank_prefix_beats_history_and_ties_break_stably() {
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
        assert!(tied.iter().all(|item| item.score == 5));
    }

    #[test]
    fn title_boost_handles_multibyte_utf8_and_char_length_ties() {
        assert_eq!(title_boost("日历", "ab"), 0);
        assert_eq!(title_boost("日历导出", "日历"), PREFIX_TITLE_BOOST);
        assert_eq!(title_boost("  SparkApp  ", "spark"), PREFIX_TITLE_BOOST);
        assert_eq!(title_boost("Spark", "SPARK"), EXACT_TITLE_BOOST);

        // "日" is 3 UTF-8 bytes (1 char), "aa" is 2 UTF-8 bytes (2 chars): shorter char count wins.
        let mut items = vec![
            ranked_item("ascii2", "aa", 10),
            ranked_item("cjk1", "日", 10),
        ];
        rank_items_smart(&mut items, "", None, &HashMap::new());
        assert_eq!(items[0].id, "cjk1");
        assert_eq!(items[1].id, "ascii2");
    }
}
