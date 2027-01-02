use super::rank::{Entry, cap, items, truncate_chars};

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
            title: "My rusty old bike".into(),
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

    let ranked = items(&merged, "rust", 10);
    assert_eq!(ranked[0].title, "Rust 异步编程指南 🚀");

    let sample_cjk = "历史记录搜索🚀中文边界截断检查";
    assert_eq!(truncate_chars(sample_cjk, 0), "");
    assert_eq!(truncate_chars(sample_cjk, 8), "历史记录搜索🚀…");
    assert_eq!(
        truncate_chars(sample_cjk, sample_cjk.chars().count()),
        sample_cjk
    );
    for cap_len in 0..=18 {
        let out = truncate_chars(sample_cjk, cap_len);
        assert!(out.chars().count() <= cap_len);
    }
}
