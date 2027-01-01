#![allow(unused_imports)]
use super::*;

#[allow(unused_imports)]
use super::tests_support::*;

#[test]
fn browse_path_is_not_cached_across_directory_changes() {
    let root = tempfile::tempdir().unwrap();
    let file = root.path().join("live.txt");
    std::fs::write(&file, b"a").unwrap();
    let listing = format!("{}/", root.path().display());
    let (_, items) = browse_path(&listing, 10);
    assert!(items.iter().any(|item| item.title == "live.txt"));
    std::fs::remove_file(&file).unwrap();
    let (_, items) = browse_path(&listing, 10);
    assert!(items.iter().all(|item| item.title != "live.txt"));
}

#[test]
fn search_cache_expires_and_evicts_the_oldest_key() {
    let mut cache = FileSearchCache::default();
    let root = PathBuf::from("/cache/root");
    let now = Instant::now();
    cache.insert(
        root.clone(),
        "alpha".into(),
        4,
        vec![file_item("alpha", "alpha", false, 1)],
        now,
    );
    assert_eq!(cache.get(&root, "alpha", 4, now).unwrap().len(), 1);
    assert!(cache.get(&root, "alpha", 3, now).is_none());
    assert!(
        cache
            .get(&root, "alpha", 4, now + SEARCH_CACHE_TTL)
            .is_none()
    );

    let other = PathBuf::from("/cache/other");
    cache.insert(
        other.clone(),
        "alpha".into(),
        4,
        vec![file_item("other", "other", false, 1)],
        now,
    );
    assert_eq!(
        cache.get(&other, "alpha", 4, now).unwrap()[0].title,
        "other"
    );

    let mut cache = FileSearchCache::default();
    let fresh = now + SEARCH_CACHE_TTL;
    cache.insert(root.clone(), "stale".into(), 1, Vec::new(), now);
    for index in 0..SEARCH_CACHE_CAPACITY {
        cache.insert(root.clone(), format!("q{index}"), 1, Vec::new(), fresh);
    }
    assert!(cache.get(&root, "stale", 1, fresh).is_none());
    assert!(cache.get(&root, "q0", 1, fresh).is_some());
    cache.insert(
        root.clone(),
        "q0".into(),
        1,
        vec![file_item("refreshed", "refreshed", false, 1)],
        fresh,
    );
    cache.insert(root.clone(), "overflow".into(), 1, Vec::new(), fresh);
    assert_eq!(
        cache.get(&root, "q0", 1, fresh).unwrap()[0].title,
        "refreshed"
    );
    assert!(cache.get(&root, "q1", 1, fresh).is_none());
    assert!(cache.get(&root, "overflow", 1, fresh).is_some());
    assert_eq!(cache.entries.len(), SEARCH_CACHE_CAPACITY);
}

#[tokio::test]
#[allow(clippy::await_holding_lock)]
async fn filename_search_cache_hits_until_ttl_and_ignores_cancelled_results() {
    let _guard = cache_test_lock();
    clear_search_cache();
    let root = tempfile::tempdir().unwrap();
    for name in ["alpha-one.txt", "alpha-two.txt", "alpha-three.txt"] {
        std::fs::write(root.path().join(name), b"x").unwrap();
    }

    let first = search_file_names(root.path(), "Alpha", 10, CancellationToken::new(), false).await;
    assert_eq!(first.len(), 3);

    std::fs::remove_file(root.path().join("alpha-three.txt")).unwrap();
    let cached = search_file_names(root.path(), "alpha", 10, CancellationToken::new(), false).await;
    assert_eq!(cached.len(), 3, "normalized repeat must hit the cache");

    let narrow = search_file_names(root.path(), "alpha", 1, CancellationToken::new(), false).await;
    assert_eq!(narrow.len(), 1, "limit is part of the cache key");

    backdate_search_cache();
    let refreshed =
        search_file_names(root.path(), "alpha", 10, CancellationToken::new(), false).await;
    assert_eq!(refreshed.len(), 2, "expired entries must scan again");

    clear_search_cache();
    let primed = search_file_names(root.path(), "alpha", 10, CancellationToken::new(), false).await;
    assert_eq!(primed.len(), 2);
    let token = CancellationToken::new();
    token.cancel();
    let cancelled = search_file_names(root.path(), "alpha", 10, token, false).await;
    assert!(cancelled.is_empty());
    std::fs::write(root.path().join("alpha-four.txt"), b"x").unwrap();
    let still_cached =
        search_file_names(root.path(), "alpha", 10, CancellationToken::new(), false).await;
    assert_eq!(
        still_cached.len(),
        2,
        "a cancelled request must not replace the cache"
    );

    clear_search_cache();
    let _cancel_walk = CancelWalkGuard::after(1);
    let partial =
        search_file_names(root.path(), "alpha", 10, CancellationToken::new(), false).await;
    drop(_cancel_walk);
    assert!(partial.len() < 3);
    let complete =
        search_file_names(root.path(), "alpha", 10, CancellationToken::new(), false).await;
    assert_eq!(
        complete.len(),
        3,
        "a cancelled walk must not cache a partial result"
    );
}

#[test]
fn browse_ranks_pinyin_bands_and_keeps_empty_prefix_behavior() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path();
    std::fs::write(dir.join("xm.txt"), b"x").unwrap();
    std::fs::write(dir.join("notes.txt"), b"n").unwrap();
    std::fs::write(dir.join("项目计划.md"), b"p").unwrap();
    std::fs::write(dir.join("备份项目.md"), b"b").unwrap();
    std::fs::create_dir(dir.join("项目报告")).unwrap();
    std::fs::write(dir.join("计划草案.md"), b"j").unwrap();

    let (_, items) = browse_path(&format!("{}/xm", dir.display()), 10);
    let titles: Vec<_> = items.iter().map(|item| item.title.as_str()).collect();
    assert_eq!(titles, vec!["xm.txt", "项目报告", "项目计划.md"]);
    let exact = items.iter().find(|item| item.title == "xm.txt").unwrap();
    let folder = items.iter().find(|item| item.title == "项目报告").unwrap();
    assert!(exact.score >= MatchClass::ExactPrefix.base() - 10);
    assert!(folder.score < MatchClass::FullPinyin.base());
    assert!(folder.score >= MatchClass::Initials.base() - 10);
    assert!(exact.score - folder.score > 1_200);
    assert!(items.windows(2).all(|pair| pair[0].score > pair[1].score));

    let (_, spelled) = browse_path(&format!("{}/xiangmu", dir.display()), 10);
    let spelled: Vec<_> = spelled.iter().map(|item| item.title.as_str()).collect();
    assert_eq!(spelled, vec!["项目报告", "项目计划.md"]);

    let (_, han) = browse_path(&format!("{}/计划", dir.display()), 10);
    assert_eq!(han[0].title, "计划草案.md");
    assert_eq!(han[1].title, "项目计划.md");
    assert!(han[0].score >= MatchClass::ExactPrefix.base() - 10);
    assert!(
        han[1].score < MatchClass::ExactPrefix.base() - 1_000,
        "a han substring stays below an exact prefix"
    );

    let listing = format!("{}/", dir.display());
    let (_, all) = browse_path(&listing, 10);
    assert_eq!(all[0].kind, ItemKind::Directory);
    assert!(all.windows(2).all(|pair| pair[0].score > pair[1].score));
}

#[test]
fn walk_matches_pinyin_and_keeps_literal_and_skip_rules() {
    let _guard = cache_test_lock();
    let root = tempfile::tempdir().unwrap();
    std::fs::write(root.path().join("项目.pdf"), b"a").unwrap();
    std::fs::write(root.path().join("2024项目.pdf"), b"b").unwrap();
    std::fs::write(root.path().join("备份项目.md"), b"c").unwrap();
    std::fs::write(root.path().join("备份-项目.md"), b"d").unwrap();
    std::fs::write(root.path().join("about.txt"), b"e").unwrap();
    std::fs::write(root.path().join("notes.txt"), b"n").unwrap();
    std::fs::create_dir_all(root.path().join("node_modules").join("pkg")).unwrap();
    std::fs::write(
        root.path().join("node_modules").join("pkg").join("项目.js"),
        b"z",
    )
    .unwrap();

    let token = CancellationToken::new();
    let initials = walk_blocking(root.path(), "xm", 10, &token);
    let titles: Vec<_> = initials.iter().map(|item| item.title.as_str()).collect();
    assert!(titles.contains(&"项目.pdf"));
    assert!(titles.contains(&"2024项目.pdf"));
    assert!(!titles.contains(&"备份项目.md"));
    assert!(!titles.contains(&"备份-项目.md"));
    assert!(!titles.contains(&"about.txt"));
    assert!(titles.iter().all(|title| !title.ends_with(".js")));

    let spelled = walk_blocking(root.path(), "xiangmu", 10, &token);
    let titles: Vec<_> = spelled.iter().map(|item| item.title.as_str()).collect();
    assert!(titles.contains(&"项目.pdf"));
    assert!(titles.contains(&"2024项目.pdf"));
    assert!(titles.contains(&"备份-项目.md"));
    assert!(!titles.contains(&"备份项目.md"));

    let notes = walk_blocking(root.path(), "notes", 10, &token);
    assert_eq!(notes.len(), 1);
    assert!(notes[0].path.as_deref().unwrap().ends_with("notes.txt"));

    token.cancel();
    assert!(walk_blocking(root.path(), "xiangmu", 10, &token).is_empty());
}

#[test]
fn pinyin_index_hot_scan_anchors_common_folders_and_full_scan_goes_wider() {
    let root = tempfile::tempdir().unwrap();
    std::fs::create_dir(root.path().join("Desktop")).unwrap();
    std::fs::write(root.path().join("Desktop").join("项目计划.md"), b"a").unwrap();
    std::fs::create_dir_all(
        root.path()
            .join("Documents")
            .join("node_modules")
            .join("pkg"),
    )
    .unwrap();
    std::fs::write(root.path().join("Documents").join("备份项目.md"), b"b").unwrap();
    std::fs::write(
        root.path()
            .join("Documents")
            .join("node_modules")
            .join("pkg")
            .join("项目.js"),
        b"z",
    )
    .unwrap();
    std::fs::create_dir(root.path().join("Downloads")).unwrap();
    std::fs::write(root.path().join("Downloads").join("2024项目.pdf"), b"c").unwrap();
    std::fs::write(root.path().join("别处项目.txt"), b"d").unwrap();
    std::fs::create_dir_all(root.path().join("other").join("sub").join("nested")).unwrap();
    std::fs::write(
        root.path().join("other").join("sub").join("浅层项目.md"),
        b"s",
    )
    .unwrap();
    std::fs::write(
        root.path()
            .join("other")
            .join("sub")
            .join("nested")
            .join("深层项目.md"),
        b"n",
    )
    .unwrap();
    std::fs::create_dir_all(root.path().join("Library").join("项目")).unwrap();
    std::fs::write(
        root.path().join("Library").join("项目").join("隐藏.md"),
        b"h",
    )
    .unwrap();

    let token = CancellationToken::new();
    let hits = pinyin_index_hits(root.path(), "xm", 10, &token);
    let titles: Vec<_> = hits.iter().map(|item| item.title.as_str()).collect();
    assert!(titles.contains(&"项目计划.md"), "{titles:?}");
    assert!(titles.contains(&"2024项目.pdf"), "{titles:?}");
    assert!(!titles.contains(&"备份项目.md"), "{titles:?}");
    assert!(!titles.contains(&"别处项目.txt"), "{titles:?}");
    assert!(titles.iter().all(|title| *title != "项目.js"));

    let full = build_snapshot(root.path(), ScanKind::Full, &token).unwrap();
    let names: Vec<_> = full
        .entries
        .iter()
        .map(|entry| entry.name.as_str())
        .collect();
    assert!(names.contains(&"别处项目.txt"));
    assert!(names.contains(&"项目计划.md"));
    assert!(names.contains(&"浅层项目.md"));
    assert!(!names.contains(&"深层项目.md"));
    assert!(!names.contains(&"隐藏.md"));
    assert!(!names.contains(&"项目.js"));
    assert_eq!(PINYIN_INDEX_TTL, Duration::from_secs(60));
}
