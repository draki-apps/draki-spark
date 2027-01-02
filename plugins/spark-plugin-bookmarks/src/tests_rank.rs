use super::rank::{canonical_url, deduplicate, is_http_url, rank_bookmarks, sanitize_text};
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

    assert_eq!(canonical_url("https://user:pass@docs.rs/tokio"), None);

    let host = sample();
    let mut short_global = query("r");
    short_global.trigger = None;
    assert!(query_with(&host, short_global).unwrap().is_empty());
    let mut global_hit = query("news");
    global_hit.trigger = None;
    let global_items = query_with(&host, global_hit).unwrap();
    assert_eq!(global_items.len(), 1);
    assert_eq!(global_items[0].title, "News");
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
            title: "mytokionotes".into(),
            url: "https://blog.example.com/notes".into(),
            folder: "Reading".into(),
            last_used_us: 1_000,
            duplicate_count: 1,
        },
    ]);
    assert_eq!(deduped.len(), 2);
    assert_eq!(deduped[0].title, "Tokio Async Runtime 中文指南🚀");
    assert_eq!(deduped[0].folder, "Rust / Work");
    assert_eq!(deduped[0].duplicate_count, 2);
    assert_eq!(deduped[0].last_used_us, 5_000);

    let cross_field = rank_bookmarks(&deduped, "work 指南", 10);
    assert_eq!(cross_field.len(), 1);
    assert_eq!(cross_field[0].title, "Tokio Async Runtime 中文指南🚀");

    let tiers = vec![
        Bookmark {
            browser: "Chrome".into(),
            profile: "Default".into(),
            title: "mytokionotes".into(),
            url: "https://a.example/sub".into(),
            folder: String::new(),
            last_used_us: 86_400_000_000 * 30,
            duplicate_count: 1,
        },
        Bookmark {
            browser: "Chrome".into(),
            profile: "Default".into(),
            title: "myTokioNotes".into(),
            url: "https://a.example/camel".into(),
            folder: String::new(),
            last_used_us: 0,
            duplicate_count: 1,
        },
        Bookmark {
            browser: "Chrome".into(),
            profile: "Default".into(),
            title: "guide: tokio".into(),
            url: "https://a.example/word".into(),
            folder: String::new(),
            last_used_us: 0,
            duplicate_count: 1,
        },
    ];
    let tier_titles: Vec<_> = rank_bookmarks(&tiers, "tokio", 10)
        .into_iter()
        .map(|item| item.title)
        .collect();
    assert_eq!(
        tier_titles,
        vec!["guide: tokio", "myTokioNotes", "mytokionotes"]
    );

    let sample_cjk = "书签管理器🚀中文字符截断安全测试";
    assert_eq!(sanitize_text(sample_cjk, 0), "");
    assert_eq!(sanitize_text(sample_cjk, 7), "书签管理器🚀…");
    assert_eq!(
        sanitize_text(sample_cjk, sample_cjk.chars().count()),
        sample_cjk
    );
    assert_eq!(sanitize_text("  书签\n\t管理器  ", 10), "书签 管理器");
    for cap in 0..=15 {
        let out = sanitize_text(sample_cjk, cap);
        assert!(out.chars().count() <= cap);
    }
}
