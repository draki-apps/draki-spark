use super::rank::{Entry, cap, items, sanitize_title};

#[test]
fn multi_term_boundary_scoring_cjk_and_url_scheme_safety() {
    let raw = vec![
        Entry {
            browser: "Chrome".into(),
            profile: "Default".into(),
            title: "Rust 异步编程指南 🚀".into(),
            url: "https://docs.example.com/rust-async/".into(),
            visit_count: 10,
            last_visit_unix_us: 2_000_000,
        },
        Entry {
            browser: "Firefox".into(),
            profile: "Work".into(),
            title: String::new(),
            url: "HTTPS://DOCS.EXAMPLE.COM:443/rust-async#ch1".into(),
            visit_count: 5,
            last_visit_unix_us: 4_000_000,
        },
        Entry {
            browser: "Safari".into(),
            profile: "Default".into(),
            title: "Antitrust case notes".into(),
            url: "https://blog.other.org/post".into(),
            visit_count: 99,
            last_visit_unix_us: 9_000_000,
        },
        Entry {
            browser: "Chrome".into(),
            profile: "Default".into(),
            title: "Local".into(),
            url: "file:///etc/passwd".into(),
            visit_count: 1,
            last_visit_unix_us: 9_000_000,
        },
        Entry {
            browser: "Chrome".into(),
            profile: "Default".into(),
            title: "Script".into(),
            url: "javascript:alert(1)".into(),
            visit_count: 1,
            last_visit_unix_us: 9_000_000,
        },
        Entry {
            browser: "Chrome".into(),
            profile: "Default".into(),
            title: "Creds".into(),
            url: "https://user:secret@docs.example.com/private".into(),
            visit_count: 1,
            last_visit_unix_us: 9_000_000,
        },
    ];
    let merged = cap(raw);
    assert_eq!(merged.len(), 2);
    let async_doc = merged
        .iter()
        .find(|e| e.title.contains("异步编程"))
        .expect("merged cjk entry");
    assert_eq!(async_doc.visit_count, 15);
    assert_eq!(async_doc.last_visit_unix_us, 4_000_000);

    let multi = items(&merged, "docs 异步", 10);
    assert_eq!(multi.len(), 1);
    assert_eq!(multi[0].title, "Rust 异步编程指南 🚀");

    let boundary_entries = vec![
        Entry {
            browser: "Safari".into(),
            profile: "Default".into(),
            title: "antitrust".into(),
            url: "https://a.example/sub".into(),
            visit_count: 500,
            last_visit_unix_us: 9_000_000,
        },
        Entry {
            browser: "Safari".into(),
            profile: "Default".into(),
            title: "asyncRust".into(),
            url: "https://a.example/camel".into(),
            visit_count: 10,
            last_visit_unix_us: 1_000_000,
        },
        Entry {
            browser: "Safari".into(),
            profile: "Default".into(),
            title: "guide: rust".into(),
            url: "https://a.example/word".into(),
            visit_count: 1,
            last_visit_unix_us: 0,
        },
    ];
    let ranked_titles: Vec<_> = items(&boundary_entries, "rust", 10)
        .into_iter()
        .map(|item| item.title)
        .collect();
    assert_eq!(ranked_titles, vec!["guide: rust", "asyncRust", "antitrust"]);

    assert_eq!(
        sanitize_title("  历史记录\n\t搜索 🚀  中文  "),
        "历史记录 搜索 🚀 中文"
    );
    let exact_160: String = "历史记录🚀".chars().cycle().take(160).collect();
    assert_eq!(sanitize_title(&exact_160), exact_160);
    let over_160 = format!("{exact_160}截断");
    let truncated = sanitize_title(&over_160);
    assert_eq!(truncated.chars().count(), 160);
    assert!(truncated.ends_with('…'));
}
