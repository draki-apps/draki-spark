use super::index::{assert_scratch_clears_on_entry, scratch_buffer_meta};
use super::rank::matches_camel_acronym;
use super::{AppEntry, AppIndex, bundle_display_name, bundle_icon_candidates};
use crate::model::{ItemAction, ItemKind};

fn entry(name: &str, path: &str, setting: bool, keywords: &[&str]) -> AppEntry {
    AppEntry {
        name: name.to_string(),
        path: path.to_string(),
        bundle_id: None,
        is_setting: setting,
        keywords: keywords
            .iter()
            .map(|keyword| (*keyword).to_string())
            .collect(),
    }
}

fn assert_send_sync<T: Send + Sync>() {}

#[test]
fn index_is_send_sync_and_dedupes_paths() {
    assert_send_sync::<AppIndex>();
    let index = AppIndex::from_entries(vec![
        entry("First", "/same", false, &[]),
        entry("Second", "/same", false, &["second"]),
        entry("Other", "/other", false, &[]),
    ]);
    assert_eq!(index.entries().len(), 2);
    assert_eq!(index.entries()[0].name, "First");
    assert!(index.search("", 5).is_empty());
    assert!(index.search("first", 0).is_empty());
}

#[test]
fn ranking_latches_after_two_launches_and_keeps_exact_names() {
    let mut index = AppIndex::from_entries(vec![
        entry("Notes", "/Apps/Notes.app", false, &["memo"]),
        entry("Notion", "/Apps/Notion.app", false, &[]),
        entry("Safari", "/Apps/Safari.app", false, &[]),
        entry(
            "Safari Technology Preview",
            "/Apps/SafariTech.app",
            false,
            &[],
        ),
    ]);
    let notes_id = "app:/Apps/Notes.app";
    let notion_id = "app:/Apps/Notion.app";
    index.record_launch("notes", notion_id);
    assert_eq!(index.search("notes", 5)[0].title, "Notes");
    index.record_launch("notes", notion_id);
    assert_eq!(index.search("notes", 5)[0].title, "Notion");

    index.record_launch("nomatch", notes_id);
    index.record_launch(notes_id, "nomatch");
    assert_eq!(index.search("nomatch", 5)[0].title, "Notes");

    let mut tie = AppIndex::from_entries(vec![
        entry("Alpha", "/Apps/Alpha.app", false, &[]),
        entry("Beta", "/Apps/Beta.app", false, &[]),
    ]);
    tie.record_launch("q", "app:/Apps/Alpha.app");
    tie.record_launch("q", "app:/Apps/Alpha.app");
    tie.record_launch("q", "app:/Apps/Beta.app");
    tie.record_launch("q", "app:/Apps/Beta.app");
    assert_eq!(tie.search("q", 5)[0].title, "Beta");
    tie.record_launch("q", "app:/Apps/Alpha.app");
    assert_eq!(tie.search("q", 5)[0].title, "Alpha");

    for _ in 0..8 {
        index.record_launch("preview", "app:/Apps/SafariTech.app");
    }
    let safari = index.search("safari", 5);
    assert_eq!(safari[0].title, "Safari");
    assert!(
        safari
            .iter()
            .any(|item| item.title == "Safari Technology Preview")
    );
    let upper = index.search("SAFARI", 5);
    assert_eq!(upper[0].title, "Safari");

    let memo = index.search("memo", 5);
    assert_eq!(memo[0].title, "Notes");
    assert!(memo[0].score < index.search("Notes", 5)[0].score);
}

#[test]
fn application_subtitle_is_path_not_bundle_identifier() {
    let index = AppIndex::from_entries(vec![AppEntry {
        name: "fastnet".to_string(),
        path: "/Applications/fastnet.app".to_string(),
        bundle_id: Some("com.fastnet.fast".to_string()),
        is_setting: false,
        keywords: vec!["com.fastnet.fast".to_string()],
    }]);
    let item = &index.search("fastnet", 1)[0];
    assert_eq!(item.title, "fastnet");
    assert_eq!(item.subtitle, "/Applications/fastnet.app");
    assert_eq!(item.icon_key, "app");
    assert!(item.badge.is_none());

    let root = tempfile::tempdir().unwrap();
    let bundle = root.path().join("Demo.app");
    std::fs::create_dir_all(bundle.join("Contents")).unwrap();
    std::fs::write(
        bundle.join("Contents").join("Info.plist"),
        r#"<?xml version="1.0" encoding="UTF-8"?>
<plist><dict>
<key>CFBundleDisplayName</key><string>Demo App</string>
<key>CFBundleName</key><string>demo</string>
<key>CFBundleIconFile</key><string>AppIcon</string>
<key>CFBundleIconName</key><string>AppIcon</string>
</dict></plist>"#,
    )
    .unwrap();
    assert_eq!(bundle_display_name(&bundle).as_deref(), Some("Demo App"));
    assert_eq!(bundle_icon_candidates(&bundle), vec!["AppIcon".to_string()]);
}

#[test]
fn settings_expose_path_actions() {
    let index = AppIndex::from_entries(vec![entry(
        "Sound",
        "/System/Library/PreferencePanes/Sound.prefPane",
        true,
        &[],
    )]);
    let item = &index.search("sound", 5)[0];
    assert_eq!(item.kind, ItemKind::SystemSetting);
    assert_eq!(item.icon_key, "setting");
    assert_eq!(
        item.id,
        "setting:/System/Library/PreferencePanes/Sound.prefPane"
    );
    assert_eq!(
        item.path.as_deref(),
        Some("/System/Library/PreferencePanes/Sound.prefPane")
    );
    assert!(matches!(item.primary_action, ItemAction::OpenPath { .. }));
    assert_eq!(item.secondary_actions[0].shortcut_hint, "Cmd+R");
    assert!(matches!(
        item.secondary_actions[0].action,
        ItemAction::RevealInFinder { .. }
    ));
    assert_eq!(item.secondary_actions[1].shortcut_hint, "Cmd+Shift+C");
    assert!(matches!(
        item.secondary_actions[1].action,
        ItemAction::CopyPath { .. }
    ));
}

#[test]
fn camel_case_acronyms_and_pinyin_match_cjk_app_names_and_keywords() {
    assert!(matches_camel_acronym("WeChat", "wc"));
    assert!(matches_camel_acronym("WeChat", "WC"));
    assert!(matches_camel_acronym("OneNote", "on"));
    assert!(matches_camel_acronym("iTerm2", "it"));
    assert!(matches_camel_acronym("iTerm2", "it2"));
    assert!(matches_camel_acronym("Visual Studio Code", "vsc"));
    assert!(matches_camel_acronym("PDFExpert", "pe"));
    assert!(!matches_camel_acronym("Safari", "s"));
    assert!(!matches_camel_acronym("Notes", "no"));

    let index = AppIndex::from_entries(vec![
        entry("Watchtower", "/Applications/Watchtower.app", false, &[]),
        entry("WeChat", "/Applications/WeChat.app", false, &["微信"]),
        entry("Console", "/Applications/Console.app", false, &[]),
        entry("OneNote", "/Applications/OneNote.app", false, &[]),
        entry(
            "Activity Monitor",
            "/Applications/ActivityMonitor.app",
            false,
            &[],
        ),
        entry("iTerm2", "/Applications/iTerm2.app", false, &[]),
        entry(
            "NetEase Music",
            "/Applications/NetEaseMusic.app",
            false,
            &["网易云音乐"],
        ),
        entry("企业微信", "/Applications/WeCom.app", false, &[]),
    ]);
    assert_eq!(index.search("wc", 5)[0].title, "WeChat");
    assert_eq!(index.search("on", 5)[0].title, "OneNote");
    assert_eq!(index.search("it", 5)[0].title, "iTerm2");
    assert_eq!(index.search("wx", 5)[0].title, "WeChat");
    assert_eq!(index.search("weixin", 5)[0].title, "WeChat");
    assert_eq!(index.search("wyy", 5)[0].title, "NetEase Music");
    assert_eq!(index.search("wangyiyun", 5)[0].title, "NetEase Music");
    assert_eq!(index.search("qywx", 5)[0].title, "企业微信");
}

#[test]
fn thread_local_matcher_reuses_scratch_and_stays_consistent_across_threads_and_cjk() {
    let index = AppIndex::from_entries(vec![
        entry(
            "Visual Studio Code",
            "/Applications/VSCode.app",
            false,
            &["code"],
        ),
        entry("WeChat", "/Applications/WeChat.app", false, &["微信"]),
        entry("企业微信", "/Applications/WeCom.app", false, &["wecom"]),
        entry(
            "NetEase Music",
            "/Applications/NetEaseMusic.app",
            false,
            &["网易云音乐"],
        ),
        entry("Safari", "/Applications/Safari.app", false, &["browser"]),
    ]);

    let queries = [
        ("vsc", "Visual Studio Code"),
        ("wx", "WeChat"),
        ("微信", "WeChat"),
        ("qywx", "企业微信"),
        ("wangyiyun", "NetEase Music"),
        ("saf", "Safari"),
    ];

    let baseline: Vec<Vec<(String, i64)>> = queries
        .iter()
        .map(|(q, top)| {
            let hits = index.search(q, 5);
            assert_eq!(hits[0].title, *top, "unexpected top result for `{q}`");
            hits.into_iter().map(|item| (item.id, item.score)).collect()
        })
        .collect();

    let (ptr_before, cap_before) = scratch_buffer_meta();
    assert!(cap_before > 0);
    assert_scratch_clears_on_entry();

    for (expected, (q, _)) in baseline.iter().zip(queries.iter()) {
        let actual: Vec<(String, i64)> = index
            .search(q, 5)
            .into_iter()
            .map(|item| (item.id, item.score))
            .collect();
        assert_eq!(&actual, expected, "repeated search drifted for `{q}`");
    }
    let (ptr_after, cap_after) = scratch_buffer_meta();
    assert_eq!(ptr_before, ptr_after, "scratch Vec<char> reallocated");
    assert_eq!(cap_before, cap_after, "scratch capacity changed");

    std::thread::scope(|scope| {
        for worker in 0..4 {
            let index_ref = &index;
            let baseline_ref = &baseline;
            scope.spawn(move || {
                for round in 0..6 {
                    let slot = (worker + round) % queries.len();
                    let (q, _) = queries[slot];
                    let actual: Vec<(String, i64)> = index_ref
                        .search(q, 5)
                        .into_iter()
                        .map(|item| (item.id, item.score))
                        .collect();
                    assert_eq!(&actual, &baseline_ref[slot]);
                }
            });
        }
    });
}
