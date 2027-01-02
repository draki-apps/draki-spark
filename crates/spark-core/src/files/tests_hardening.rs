use std::borrow::Cow;
use std::path::{Path, PathBuf};
use std::time::Instant;

#[cfg(unix)]
use tokio_util::sync::CancellationToken;

#[cfg(unix)]
use super::tests_support::cache_test_lock;
use super::*;

#[test]
fn cache_enforces_lru_promotion_and_bounded_memory_footprint() {
    let mut cache = FileSearchCache::default();
    let root = PathBuf::from("/virtual/cache");
    let now = Instant::now();

    // Fill capacity with small entries, then access `q0` so LRU promotes it over `q1`.
    for idx in 0..SEARCH_CACHE_CAPACITY {
        cache.insert(root.clone(), format!("q{idx}"), 5, Vec::new(), now);
    }
    assert!(cache.get(&root, "q0", 5, now).is_some());
    cache.insert(root.clone(), "brand-new".into(), 5, Vec::new(), now);
    assert!(
        cache.get(&root, "q0", 5, now).is_some(),
        "recently read entry must survive LRU eviction"
    );
    assert!(
        cache.get(&root, "q1", 5, now).is_none(),
        "coldest entry must be evicted when capacity is reached"
    );
    assert_eq!(cache.entries.len(), SEARCH_CACHE_CAPACITY);

    // Insert entries with large payloads to verify the 4 MiB byte budget evicts older items.
    let mut mem_cache = FileSearchCache::default();
    let large_blob = "x".repeat(64 * 1024);
    let heavy_items: Vec<_> = (0..6)
        .map(|i| file_item(&format!("item-{i}-{large_blob}"), &large_blob, false, 10))
        .collect();
    for idx in 0..16 {
        mem_cache.insert(
            root.clone(),
            format!("heavy-{idx}"),
            10,
            heavy_items.clone(),
            now,
        );
        assert!(
            mem_cache.total_bytes <= SEARCH_CACHE_MAX_BYTES,
            "cache memory {} exceeded cap {}",
            mem_cache.total_bytes,
            SEARCH_CACHE_MAX_BYTES
        );
    }
    assert!(mem_cache.entries.len() < 16);
    assert!(mem_cache.get(&root, "heavy-0", 10, now).is_none());
    assert!(mem_cache.get(&root, "heavy-15", 10, now).is_some());

    // Single entry larger than the total cache byte budget is skipped rather than exceeding cap.
    let giant_blob = "g".repeat(SEARCH_CACHE_MAX_BYTES + 1024);
    let giant_item = vec![file_item(&giant_blob, &giant_blob, false, 1)];
    let before_bytes = mem_cache.total_bytes;
    mem_cache.insert(root.clone(), "giant".into(), 10, giant_item, now);
    assert!(mem_cache.get(&root, "giant", 10, now).is_none());
    assert_eq!(mem_cache.total_bytes, before_bytes);

    mem_cache.clear();
    assert_eq!(mem_cache.total_bytes, 0);
    assert!(mem_cache.entries.is_empty());
}

#[test]
fn warm_cache_query_normalization_borrows_lowercase_and_cjk_without_allocating() {
    assert!(matches!(
        normalize_cache_query("report.pdf"),
        Cow::Borrowed("report.pdf")
    ));
    assert!(matches!(
        normalize_cache_query("项目计划"),
        Cow::Borrowed("项目计划")
    ));
    assert!(matches!(
        normalize_cache_query("微信123"),
        Cow::Borrowed("微信123")
    ));
    assert!(matches!(
        normalize_cache_query("Report.PDF"),
        Cow::Owned(ref s) if s == "report.pdf"
    ));
    assert!(matches!(
        normalize_cache_query("微信WeChat"),
        Cow::Owned(ref s) if s == "微信wechat"
    ));
}

#[test]
fn windows_drive_unc_and_cjk_paths_work_cleanly_across_os() {
    assert!(is_windows_unc_path(r"\\server\share"));
    assert!(is_windows_unc_path(r"\\server\共享\报告.pdf"));
    assert!(is_windows_unc_path(r"\\?\C:\work\项目"));
    assert!(!is_windows_unc_path(r"\single\backslash"));
    assert!(!is_windows_unc_path(r"\\\triple"));
    assert!(!is_windows_unc_path("/unix/path"));

    assert!(is_path_browse_query(r"\\server\share\"));
    assert!(is_path_browse_query(r"\\server\共享\项目"));
    assert!(is_path_browse_query(r"C:\项目\报告.md"));

    assert_eq!(
        browse_target(r"\\server\share\"),
        (PathBuf::from(r"\\server\share"), String::new(), false)
    );
    assert_eq!(
        browse_target(r"\\server\共享\项目计划"),
        (
            PathBuf::from(r"\\server\共享"),
            "项目计划".to_string(),
            false
        )
    );
    assert_eq!(
        browse_target(r"\\server\share\.secret"),
        (
            PathBuf::from(r"\\server\share"),
            ".secret".to_string(),
            true
        )
    );
    assert_eq!(
        browse_target(r"C:\Workspace\dev\"),
        (PathBuf::from(r"C:\Workspace\dev"), String::new(), false)
    );

    assert!(equivalent_paths("C:/work/项目/", r"c:\work\项目"));
    assert!(equivalent_paths(
        r"\\server\共享\文档\",
        r"\\server\共享\文档"
    ));
    assert_eq!(
        directory_autocomplete(r"\\server\共享\项目"),
        r"\\server\共享\项目\"
    );

    // Cross-OS Windows home shortening handles mixed slash separators and CJK subdirectories.
    let win_home = Path::new(r"C:\Profiles\ada");
    assert_eq!(
        shorten_with_home("c:/Profiles/ada/文档/项目报告.pdf", win_home),
        "~/文档/项目报告.pdf"
    );
    assert_eq!(shorten_with_home(r"C:\Profiles\ada\", win_home), "~");

    let unc_home = Path::new(r"\\corp\homes\ada");
    assert_eq!(
        shorten_with_home(r"\\corp\homes\ada\项目\notes.md", unc_home),
        "~/项目/notes.md"
    );
}

#[cfg(unix)]
#[test]
fn symlink_cycles_non_utf8_names_and_unreadable_dirs_never_loop_or_panic() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::fs::{PermissionsExt, symlink};

    let _guard = cache_test_lock();
    let root = tempfile::tempdir().expect("tempdir");

    // 1. Symlink loops: self-loop, mutual a <-> b loop, broken link, and common-folder cycles.
    let dir_a = root.path().join("dir_a");
    let dir_b = root.path().join("dir_b");
    let desktop = root.path().join("Desktop");
    std::fs::create_dir(&dir_a).expect("dir_a");
    std::fs::create_dir(&dir_b).expect("dir_b");
    std::fs::create_dir(&desktop).expect("Desktop");
    symlink(&dir_b, dir_a.join("to_b")).expect("a -> b");
    symlink(&dir_a, dir_b.join("to_a")).expect("b -> a");
    symlink(&desktop, desktop.join("self_loop")).expect("Desktop/self_loop -> Desktop");
    symlink(&desktop, root.path().join("Documents")).expect("Documents -> Desktop");
    symlink(root.path(), root.path().join("Downloads")).expect("Downloads -> root cycle");
    symlink(
        root.path().join("missing_target"),
        root.path().join("broken_report_link.txt"),
    )
    .expect("broken link");

    // 2. CJK + non-UTF8 OS filenames (APFS rejects raw non-UTF8 on disk with EILSEQ, while
    // Linux ext4/tmpfs allows it; in-memory OsStr path handling is verified on every Unix OS).
    std::fs::write(desktop.join("季度项目报告.pdf"), b"cjk").expect("write cjk");
    let non_utf8_name = OsStr::from_bytes(b"report_\xff_draft.rs");
    let non_utf8_path = root.path().join(non_utf8_name);
    assert_eq!(detect_language(&non_utf8_path), "rust");
    let (_, split_prefix) = split_final_component(&non_utf8_path);
    assert!(split_prefix.starts_with("report_"));
    let _ = normalize_compare_key(&non_utf8_path);
    let non_utf8_created = std::fs::write(&non_utf8_path, b"fn main() {}\n").is_ok();

    // 3. Unreadable directory (permission denied).
    let locked_dir = root.path().join("locked_vault");
    std::fs::create_dir(&locked_dir).expect("create locked");
    std::fs::write(locked_dir.join("report_inside.txt"), b"secret").expect("write inside");
    std::fs::set_permissions(&locked_dir, std::fs::Permissions::from_mode(0o000))
        .expect("chmod 000");

    let cancel = CancellationToken::new();
    let broken_hits = walk_blocking(root.path(), "broken_report", 20, &cancel);
    let cjk_hits = walk_blocking(root.path(), "jd", 20, &cancel);
    let pinyin_hits = pinyin_index_hits(root.path(), "jdxm", 20, &cancel);
    let full_snapshot = build_snapshot(root.path(), ScanKind::Full, &cancel).expect("full scan");
    let (_, browsed) = browse_path(&format!("{}/", desktop.display()), 50);

    // Restore permissions before assertions so tempdir cleanup always succeeds.
    std::fs::set_permissions(&locked_dir, std::fs::Permissions::from_mode(0o700))
        .expect("restore chmod 700");

    if non_utf8_created {
        let non_utf8_hits = walk_blocking(root.path(), "report_", 20, &cancel);
        assert!(
            non_utf8_hits
                .iter()
                .any(|item| item.title.starts_with("report_")),
            "on-disk non-UTF8 filename must match lossily: {non_utf8_hits:?}"
        );
    }
    assert!(
        broken_hits
            .iter()
            .any(|item| item.title == "broken_report_link.txt"),
        "broken symlink entry must still surface without crashing: {broken_hits:?}"
    );
    assert!(
        cjk_hits.iter().any(|item| item.title == "季度项目报告.pdf"),
        "CJK pinyin initials must match: {cjk_hits:?}"
    );
    assert_eq!(
        pinyin_hits
            .iter()
            .filter(|item| item.title == "季度项目报告.pdf")
            .count(),
        1,
        "symlink cycles must terminate cleanly without duplicating Desktop entries: {pinyin_hits:?}"
    );
    assert!(
        full_snapshot
            .entries
            .iter()
            .any(|entry| entry.name == "季度项目报告.pdf")
    );
    assert!(browsed.iter().any(|item| item.title == "季度项目报告.pdf"));
}
