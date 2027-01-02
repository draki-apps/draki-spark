use super::rank::{canonical_url, deduplicate, is_http_url, rank_bookmarks, truncate_chars};
use super::tests::{query, sample};
use super::{Bookmark, query_with};

#[test]
fn deduplicates_canonical_urls_and_scores_multi_term_and_cjk_boundaries() {
    assert!(!is_http_url("javascript:alert(1)"));
    assert!(!is_http_url("data:text/html,hi"));
    assert!(!is_http_url("file:///etc/hosts"));
    assert!(!is_http_url("https://bad.example/\nleak"));
    assert_eq!(
        canonical_url("HTTPS://Docs.RS:443/tokio/#top").as_deref(),
        Some("https://docs.rs/tokio")
    );
    assert_eq!(
        canonical_url("http://example.com:80/").as_deref(),
        Some("http://example.com")
    );
    assert_ne!(
        canonical_url("https://docs.rs/releases/search?query=tokio"),
        canonical_url("https://docs.rs/releases/search?query=serde")
    );

    let host = sample();
    let mut short_global = query("r");
    short_global.trigger = None;
    assert!(query_with(&host, short_global).unwrap().is_empty());
    let mut global_hit = query("news");
    global_hit.trigger = None;
    assert_eq!(query_with(&host, global_hit).unwrap().len(), 1);
    let mut foreign_trigger = query("news");
    foreign_trigger.trigger = Some("hist".into());
    assert!(query_with(&host, foreign_trigger).unwrap().is_empty());

    let deduped = deduplicate(vec![
        Bookmark {
            browser: "Chrome".into(),
            profile: "Default".into(),
            title: "https://docs.rs/tokio".into(),
            url: "https://docs.rs/tokio/".into(),
            folder: String::new(),
            last_used_us: 1_000,
            duplicate_count: 1,
        },
        Bookmark {
            browser: "Firefox".into(),
            profile: "default".into(),
            title: "Tokio Async Runtime 中文指南🚀".into(),
            url: "HTTPS://DOCS.RS:443/tokio#intro".into(),
            folder: "Rust / Work".into(),
            last_used_us: 5_000,
            duplicate_count: 1,
        },
        Bookmark {
            browser: "Chrome".into(),
            profile: "Default".into(),
            title: "unrelated tokio blog".into(),
            url: "https://blog.example.com/my-tokio-notes".into(),
            folder: "Reading".into(),
            last_used_us: 1_000,
            duplicate_count: 1,
        },
    ]);
    assert_eq!(deduped.len(), 2);
    assert_eq!(deduped[0].title, "Tokio Async Runtime 中文指南🚀");
    assert_eq!(deduped[0].folder, "Rust / Work");

    let cross_field = rank_bookmarks(&deduped, "work 指南", 10);
    assert_eq!(cross_field.len(), 1);
    assert_eq!(cross_field[0].title, "Tokio Async Runtime 中文指南🚀");

    let ranked = rank_bookmarks(&deduped, "tokio", 10);
    assert_eq!(ranked[0].title, "Tokio Async Runtime 中文指南🚀");

    let sample_cjk = "书签管理器🚀中文字符截断安全测试";
    assert_eq!(truncate_chars(sample_cjk, 0), "");
    assert_eq!(truncate_chars(sample_cjk, 7), "书签管理器🚀…");
    assert_eq!(
        truncate_chars(sample_cjk, sample_cjk.chars().count()),
        sample_cjk
    );
    for cap in 0..=15 {
        let out = truncate_chars(sample_cjk, cap);
        assert!(out.chars().count() <= cap);
    }
}
