use std::sync::Arc;

use super::*;

fn t(secs: i64) -> i64 {
    secs * 1_000
}

#[test]
fn sqlite_persistence_dedup_and_reload() {
    let dir = tempfile::tempdir().expect("tempdir");
    let db_path = dir.path().join("query_history.sqlite");

    {
        let store = QueryHistoryStore::open(&db_path).expect("open store");
        let first = store
            .record_at("gg rust async", Some("gg"), t(10))
            .expect("recorded");
        assert_eq!(first.use_count, 1);
        store
            .record_at("cb invoice", Some("cb"), t(20))
            .expect("recorded");
        let bumped = store
            .record_at("GG Rust Async", Some("gg"), t(30))
            .expect("deduped");
        assert_eq!(bumped.id, first.id);
        assert_eq!(bumped.use_count, 2);
        assert_eq!(bumped.query, "GG Rust Async");
        assert_eq!(bumped.created_ms, t(10));
        assert_eq!(bumped.last_used_ms, t(30));
    }

    let reloaded = QueryHistoryStore::open(&db_path).expect("reload store");
    assert_eq!(reloaded.len(), 2);
    let recent = reloaded.recent(10);
    assert_eq!(recent[0].query, "GG Rust Async");
    assert_eq!(recent[0].use_count, 2);
    assert_eq!(recent[1].query, "cb invoice");

    assert!(reloaded.delete(recent[0].id));
    assert!(!reloaded.delete(99_999));
    assert_eq!(reloaded.len(), 1);
    assert!(reloaded.delete_query("CB INVOICE"));
    assert!(reloaded.is_empty());

    reloaded.record_at("cargo test", None, t(40)).expect("rec");
    reloaded.clear();
    assert!(reloaded.is_empty());
}

#[test]
fn bounded_eviction_and_enabled_toggle() {
    let store = QueryHistoryStore::in_memory_with_config(QueryHistoryConfig {
        max_entries: 3,
        enabled: true,
    });
    store.record_at("alpha", None, t(1));
    store.record_at("beta", None, t(2));
    store.record_at("gamma", None, t(3));
    store.record_at("delta", None, t(4));

    let recent = store.recent(10);
    assert_eq!(recent.len(), 3);
    assert_eq!(
        recent.iter().map(|e| e.query.as_str()).collect::<Vec<_>>(),
        vec!["delta", "gamma", "beta"]
    );

    store.set_max_entries(2);
    assert_eq!(store.len(), 2);
    assert_eq!(store.recent(10)[1].query, "gamma");

    store.set_enabled(false);
    assert!(store.record_at("epsilon", None, t(5)).is_none());
    assert_eq!(store.len(), 2);
}

#[test]
fn privacy_and_noise_filter_rejects_secrets_and_noise() {
    assert!(!should_record("", None));
    assert!(!should_record("   ", None));
    assert!(!should_record("a", None));
    assert!(should_record("ab", None));
    assert!(!should_record(&"x".repeat(DEFAULT_MAX_CHARS + 1), None));

    // Sensitive triggers.
    assert!(!should_record("github password", Some("bw")));
    assert!(!should_record("prod token", Some("Bitwarden")));
    assert!(!should_record("bw github", None));
    assert!(!should_record("2fa stripe", None));
    assert!(!should_record("otp banking", None));
    assert!(!should_record("secret db_url", None));
    assert!(!should_record("pass gmail", None));

    // Token / key / JWT / PEM patterns.
    assert!(!should_record("sk-1234567890abcdef", None));
    assert!(!should_record("ghp_1234567890abcdef123456", None));
    assert!(!should_record("github_pat_1234567890abcdef", None));
    assert!(!should_record("AKIAIOSFODNN7EXAMPLE", None));
    assert!(!should_record(
        "Authorization: Bearer eyJhbGciOiJIUzI1NiJ9",
        None
    ));
    assert!(!should_record(
        "eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.dozjgNryP4J3jVmNHl0w5N_XgL0n3I9PlFUP0THsR8U",
        None
    ));
    assert!(!should_record("-----BEGIN RSA PRIVATE KEY-----", None));

    // Safe everyday launcher queries.
    assert!(should_record("gg rust book", Some("gg")));
    assert!(should_record("cb invoice 2027", Some("cb")));
    assert!(should_record("设置 深色模式", None));
}

#[test]
fn autosuggest_preserves_prefix_case_and_handles_utf8_cjk_emoji() {
    let store = QueryHistoryStore::in_memory();
    store.record_at("GitHub Pull Requests", Some("gh"), t(100));
    store.record_at("gh status", Some("gh"), t(90));
    store.record_at("设置 深色模式 🌙", None, t(110));
    store.record_at("🚀 launch checklist", None, t(120));

    let m = AutosuggestEngine::suggest_at("git", &store, t(120)).expect("match");
    assert_eq!(m.full_query, "gitHub Pull Requests");
    assert_eq!(m.ghost_suffix, "Hub Pull Requests");
    assert_eq!(m.accept_full("git"), "gitHub Pull Requests");

    // Identical query must not produce a redundant ghost suggestion.
    assert!(AutosuggestEngine::suggest_at("GitHub Pull Requests", &store, t(120)).is_none());

    // CJK + emoji UTF-8 boundaries.
    let cjk = AutosuggestEngine::suggest_at("设置", &store, t(120)).expect("cjk match");
    assert_eq!(cjk.ghost_suffix, " 深色模式 🌙");
    assert_eq!(cjk.accept_next_word("设置"), "设置 深色模式");

    let emoji = AutosuggestEngine::suggest_at("🚀 ", &store, t(120)).expect("emoji match");
    assert_eq!(emoji.ghost_suffix, "launch checklist");
    assert_eq!(emoji.accept_next_word("🚀 "), "🚀 launch");

    // Word-by-word acceptance on ASCII path/query.
    assert_eq!(
        AutosuggestEngine::accept_next_word("git", "gitHub Pull Requests"),
        "gitHub"
    );
    assert_eq!(
        AutosuggestEngine::accept_next_word("gitHub", "gitHub Pull Requests"),
        "gitHub Pull"
    );
}

#[test]
fn navigator_cycles_empty_and_prefix_and_restores_draft() {
    let store = QueryHistoryStore::in_memory();
    store.record_at("cargo build", None, t(10));
    store.record_at("gg rust", Some("gg"), t(20));
    store.record_at("cargo test --all", None, t(30));

    let mut nav = HistoryNavigator::new();

    // Empty input cycles full MRU list.
    assert_eq!(
        nav.step_older("", &store).as_deref(),
        Some("cargo test --all")
    );
    assert_eq!(
        nav.step_older("cargo test --all", &store).as_deref(),
        Some("gg rust")
    );
    assert_eq!(
        nav.step_older("gg rust", &store).as_deref(),
        Some("cargo build")
    );
    // Clamps at oldest.
    assert_eq!(
        nav.step_older("cargo build", &store).as_deref(),
        Some("cargo build")
    );
    assert_eq!(nav.step_newer(&store).as_deref(), Some("gg rust"));
    assert_eq!(nav.step_newer(&store).as_deref(), Some("cargo test --all"));
    // Stepping past newest restores empty draft and resets.
    assert_eq!(nav.step_newer(&store).as_deref(), Some(""));
    assert!(!nav.is_active());

    // Prefix-filtered cycling preserves exact typed draft.
    assert_eq!(
        nav.step_older("car", &store).as_deref(),
        Some("cargo test --all")
    );
    assert_eq!(nav.draft_query(), Some("car"));
    assert_eq!(
        nav.step_older("cargo test --all", &store).as_deref(),
        Some("cargo build")
    );
    assert_eq!(nav.step_newer(&store).as_deref(), Some("cargo test --all"));
    assert_eq!(nav.step_newer(&store).as_deref(), Some("car"));
    assert!(!nav.is_active());

    // Reset clears mid-cycle state cleanly.
    nav.step_older("car", &store);
    nav.reset();
    assert!(!nav.is_active());
    assert!(nav.step_newer(&store).is_none());
}

#[test]
fn fuzzy_search_ranks_and_returns_valid_utf8_highlight_ranges() {
    let store = QueryHistoryStore::in_memory();
    store.record_at("alpha rust notes", None, t(10));
    store.record_at("rustlings tutorial", None, t(20));
    store.record_at("untrusted source", None, t(30));
    store.record_at("r u s t spaced", None, t(40));
    store.record_at("深色主题 设置", None, t(50));

    // Empty query returns MRU.
    let mru = search_history(&store, "", 3);
    assert_eq!(mru.len(), 3);
    assert_eq!(mru[0].entry.query, "深色主题 设置");

    // Prefix > word-boundary > substring > subsequence.
    let hits = search_history(&store, "rust", 10);
    assert_eq!(hits.len(), 4);
    assert_eq!(hits[0].entry.query, "rustlings tutorial");
    assert_eq!(hits[0].match_kind, HistoryMatchKind::Prefix);
    assert_eq!(hits[1].entry.query, "alpha rust notes");
    assert_eq!(hits[1].match_kind, HistoryMatchKind::WordBoundary);
    assert_eq!(hits[2].entry.query, "untrusted source");
    assert_eq!(hits[2].match_kind, HistoryMatchKind::Substring);
    assert_eq!(hits[3].entry.query, "r u s t spaced");
    assert_eq!(hits[3].match_kind, HistoryMatchKind::Subsequence);

    for hit in &hits {
        let mut prev_end = 0;
        for &(start, end) in &hit.match_ranges {
            assert!(start >= prev_end && start < end);
            assert!(hit.entry.query.is_char_boundary(start));
            assert!(hit.entry.query.is_char_boundary(end));
            prev_end = end;
        }
    }

    // CJK highlight span validity.
    let cjk_hits = search_history(&store, "主题", 5);
    assert_eq!(cjk_hits.len(), 1);
    let (s, e) = cjk_hits[0].match_ranges[0];
    assert_eq!(&cjk_hits[0].entry.query[s..e], "主题");
}

#[test]
fn cow_snapshot_arc_shares_reads_and_isolates_concurrent_mutations() {
    let store = QueryHistoryStore::in_memory();
    for i in 0..1_000i64 {
        store.record_at(&format!("cargo test target_{i:04}"), None, t(i + 1));
    }
    assert_eq!(store.len(), 1_000);

    let snap_before = store.snapshot_arc();
    let snap_again = store.snapshot_arc();
    // Read fast path shares the exact same underlying Vec allocation (zero clone).
    assert!(Arc::ptr_eq(&snap_before, &snap_again));

    // Read operations (`suggest`, `search_history`, `HistoryNavigator`, no-op `delete`)
    // never break Arc pointer sharing.
    let suggested = store.suggest_at("cargo test target_09", t(2_000)).unwrap();
    assert_eq!(suggested.full_query, "cargo test target_0999");
    let hits = store.search_history("target_099", 5);
    assert_eq!(hits.len(), 5);
    assert_eq!(hits[0].entry.query, "cargo test target_0999");
    let mut nav = HistoryNavigator::new();
    assert_eq!(
        nav.step_older("cargo test target_099", &store).as_deref(),
        Some("cargo test target_0999")
    );
    assert_eq!(
        nav.step_older("cargo test target_0999", &store).as_deref(),
        Some("cargo test target_0998")
    );
    assert_eq!(
        nav.step_newer(&store).as_deref(),
        Some("cargo test target_0999")
    );
    assert!(!store.delete(-42));
    assert!(!store.delete_query("nonexistent query"));
    assert!(Arc::ptr_eq(&snap_before, &store.snapshot_arc()));
    drop(snap_again);

    // Mutating `record_at` while `snap_before` is still held performs copy-on-write:
    // `snap_before` remains frozen at its original 1,000 entries while the store updates.
    let inserted = store
        .record_at("fresh mru top query", None, t(5_000))
        .expect("recorded");
    let snap_after_record = store.snapshot_arc();
    assert!(!Arc::ptr_eq(&snap_before, &snap_after_record));
    assert_eq!(snap_before[0].query, "cargo test target_0999");
    assert_eq!(snap_after_record[0].query, "fresh mru top query");

    // `delete` while `snap_after_record` is held isolates the previous snapshot.
    assert!(store.delete(inserted.id));
    let snap_after_delete = store.snapshot_arc();
    assert!(!Arc::ptr_eq(&snap_after_record, &snap_after_delete));
    assert_eq!(snap_after_record[0].query, "fresh mru top query");
    assert_eq!(snap_after_delete[0].query, "cargo test target_0999");

    // `clear` while `snap_after_delete` is held swaps to an empty Arc without mutating
    // the held 999-entry snapshot.
    store.clear();
    assert!(store.is_empty());
    assert_eq!(snap_after_delete.len(), 999);
    assert_eq!(snap_before.len(), 1_000);
}
