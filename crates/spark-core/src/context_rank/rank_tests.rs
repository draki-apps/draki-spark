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

    // Test both stack path (<= 256) and heap path (> 256) for identical deterministic ordering.
    for size in [80usize, 300usize] {
        let mut batch: Vec<SearchItem> = (0..size)
            .map(|idx| ranked_item(&format!("row-{idx}"), "重复标题", (idx % 3) as i64))
            .collect();
        rank_items_smart(&mut batch, "", None, &HashMap::new());
        let top_band: Vec<_> = batch
            .iter()
            .filter(|it| it.score == 2)
            .map(|it| it.id.as_str())
            .collect();
        assert_eq!(top_band[0], "row-2");
        assert_eq!(top_band[1], "row-5");
    }
}

#[test]
fn title_boost_handles_empty_cjk_unicode_case_folding_long_queries_and_extreme_scores() {
    assert_eq!(title_boost("", ""), 0);
    assert_eq!(title_boost("   ", "spark"), 0);
    assert_eq!(title_boost("日历", ""), 0);
    assert_eq!(title_boost("日历", "ab"), 0);
    assert_eq!(title_boost("日历", "日历导出"), 0);
    assert_eq!(title_boost("日历导出", "日历"), PREFIX_TITLE_BOOST);
    assert_eq!(title_boost("  日历  ", "日历"), EXACT_TITLE_BOOST);
    assert_eq!(title_boost("Éditeur Texte", "éditeur"), PREFIX_TITLE_BOOST);
    assert_eq!(title_boost("Éditeur", "éditeur"), EXACT_TITLE_BOOST);
    assert_eq!(title_boost("Éditeur", "EDITEUR"), 0);
    assert_eq!(title_boost("Cafe\u{0301}", "CAF"), PREFIX_TITLE_BOOST);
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

    // Query exceeding 64 folded Unicode scalar values exercises `UnicodeLong` deterministically.
    let long_q = "日历工作区文档检索测试".repeat(8);
    let long_title = format!("{long_q} Extra");
    assert_eq!(title_boost(&long_q, &long_q), EXACT_TITLE_BOOST);
    assert_eq!(title_boost(&long_title, &long_q), PREFIX_TITLE_BOOST);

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
