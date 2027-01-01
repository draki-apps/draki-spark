#![allow(unused_imports)]
use super::*;

#[allow(unused_imports)]
use super::tests_support::*;

#[test]
fn merged_results_keep_exact_prefix_ahead_of_pinyin_and_drop_weak_duplicates() {
    let exact = file_item(
        "xml.txt",
        "/tmp/xml.txt",
        false,
        MatchClass::ExactPrefix.base(),
    );
    let weak = file_item(
        "example.txt",
        "/tmp/example.txt",
        false,
        MatchClass::LiteralSubstring.base(),
    );
    let pinyin = file_item(
        "项目.pdf",
        "/tmp/项目.pdf",
        false,
        MatchClass::Initials.base(),
    );
    let merged = merge_search_items(vec![weak, exact], vec![pinyin], 2);
    assert_eq!(
        merged
            .iter()
            .map(|item| item.title.as_str())
            .collect::<Vec<_>>(),
        vec!["xml.txt", "项目.pdf"]
    );

    let low = file_item(
        "项目.pdf",
        "/tmp/项目.pdf",
        false,
        MatchClass::LiteralSubstring.base(),
    );
    let high = file_item(
        "项目.pdf",
        "/tmp/项目.pdf",
        false,
        MatchClass::FullPinyin.base(),
    );
    let deduped = merge_search_items(vec![low], vec![high], 5);
    assert_eq!(deduped.len(), 1);
    assert_eq!(deduped[0].score, MatchClass::FullPinyin.base());
}

#[tokio::test]
#[allow(clippy::await_holding_lock)]
async fn pinyin_results_are_cached_only_after_a_completed_search() {
    let _guard = cache_test_lock();
    clear_search_cache();
    let root = tempfile::tempdir().unwrap();
    std::fs::write(root.path().join("项目计划.md"), b"x").unwrap();

    let found = search_file_names(root.path(), "xm", 10, CancellationToken::new(), false).await;
    assert!(found.iter().any(|item| item.title == "项目计划.md"));

    std::fs::remove_file(root.path().join("项目计划.md")).unwrap();
    let cached = search_file_names(root.path(), "XM", 10, CancellationToken::new(), false).await;
    assert!(
        cached.iter().any(|item| item.title == "项目计划.md"),
        "pinyin hits must be stored in the filename cache"
    );

    clear_search_cache();
    let gone = search_file_names(root.path(), "xm", 10, CancellationToken::new(), false).await;
    assert!(gone.iter().all(|item| item.title != "项目计划.md"));

    std::fs::write(root.path().join("项目计划.md"), b"x").unwrap();
    let token = CancellationToken::new();
    token.cancel();
    let cancelled = search_file_names(root.path(), "xm", 10, token, false).await;
    assert!(cancelled.is_empty());
    std::fs::remove_file(root.path().join("项目计划.md")).unwrap();
    let not_cached =
        search_file_names(root.path(), "xm", 10, CancellationToken::new(), false).await;
    assert!(
        not_cached.is_empty(),
        "a cancelled pinyin query must not fill the cache"
    );
    clear_search_cache();
}

#[test]
fn path_actions_fill_five_compact_slots_without_host_vscode() {
    let home = dirs::home_dir().unwrap();
    let home = home.to_string_lossy();
    let file = format!("{home}/docs/notes.txt");
    let directory = format!("{home}/docs");
    let vscode = "/Applications/Visual Studio Code.app";

    let with_editor = path_actions_with_editors(&file, false, Some(vscode));
    assert_eq!(
        action_ids(&with_editor),
        [
            "reveal-in-finder",
            "open-in-vscode",
            "copy-path",
            "copy-absolute-path",
            "copy-name",
        ]
    );
    assert!(matches!(
        &with_editor[1].action,
        ItemAction::OpenWithApp { path, app } if path == &file && app == vscode
    ));
    assert_eq!(with_editor[1].icon_key.as_deref(), Some("vscode"));
    assert!(matches!(
        &with_editor[2].action,
        ItemAction::CopyText { text } if text == "~/docs/notes.txt"
    ));
    assert!(matches!(
        &with_editor[3].action,
        ItemAction::CopyPath { path } if path == &file
    ));
    assert_eq!(with_editor[3].icon_key.as_deref(), Some("copy-absolute"));
    assert!(matches!(
        &with_editor[4].action,
        ItemAction::CopyText { text } if text == "notes.txt"
    ));
    assert_eq!(with_editor.len(), 5);

    let directory_with_editor = path_actions_with_editors(&directory, true, Some(vscode));
    assert_eq!(directory_with_editor.len(), 5);
    assert!(!action_ids(&directory_with_editor).contains(&"open-in-terminal"));

    let directory_without_editor = path_actions_with_editors(&directory, true, None);
    assert_eq!(
        action_ids(&directory_without_editor),
        [
            "reveal-in-finder",
            "open-in-terminal",
            "copy-path",
            "copy-absolute-path",
            "copy-name",
        ]
    );
    assert!(matches!(
        &directory_without_editor[1].action,
        ItemAction::OpenWithApp { path, app }
            if path == &directory && app == terminal_app()
    ));

    let absolute_dir = "/tmp/spark-notes";
    let absolute_with_editor = path_actions_with_editors(absolute_dir, true, Some(vscode));
    assert_eq!(
        action_ids(&absolute_with_editor),
        [
            "reveal-in-finder",
            "open-in-vscode",
            "copy-path",
            "copy-name",
            "open-in-terminal",
        ]
    );
    assert!(matches!(
        &absolute_with_editor[2].action,
        ItemAction::CopyPath { path } if path == absolute_dir
    ));
    let absolute_without_editor = path_actions_with_editors(absolute_dir, true, None);
    assert_eq!(
        action_ids(&absolute_without_editor),
        [
            "reveal-in-finder",
            "open-in-terminal",
            "copy-path",
            "copy-name",
        ]
    );
    let absolute_file = path_actions_with_editors("/tmp/notes.txt", false, None);
    assert_eq!(
        action_ids(&absolute_file),
        ["reveal-in-finder", "copy-path", "copy-name"]
    );
    assert!(
        absolute_file
            .iter()
            .all(|action| action.id != "open-in-terminal")
    );

    let bundle = path_actions("/tmp/Example.app");
    assert_eq!(action_ids(&bundle), ["reveal-in-finder", "copy-path"]);
    assert!(bundle.iter().all(|action| action.id != "open-in-vscode"));
    assert!(matches!(
        &bundle[1].action,
        ItemAction::CopyPath { path } if path == "/tmp/Example.app"
    ));
}

#[test]
fn windows_drive_paths_are_recognized_for_browsing_and_split_cleanly() {
    assert!(is_path_browse_query("C:/Users/dev/"));
    assert!(is_path_browse_query(r"D:\work\notes.txt"));
    assert!(!is_path_browse_query("c:relative"));
    assert!(!is_path_browse_query("12:30"));

    assert_eq!(
        browse_target("C:/Users/dev/"),
        (PathBuf::from("C:/Users/dev"), String::new(), false)
    );
    assert_eq!(
        browse_target("C:/foo"),
        (PathBuf::from("C:/"), "foo".to_string(), false)
    );
    assert_eq!(
        browse_target(r"C:\Users\dev\.env"),
        (PathBuf::from(r"C:\Users\dev"), ".env".to_string(), true)
    );
    assert!(equivalent_paths("C:/", r"C:\"));
    assert!(equivalent_paths("C:/work/", "C:/work"));
    assert_eq!(
        directory_autocomplete(r"C:\Users\dev\work"),
        "C:/Users/dev/work/"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[allow(clippy::await_holding_lock)]
async fn search_files_uses_bdd_fixture_home_dir_without_scanning_host() {
    use crate::bdd_fixture::{BddFixture, with_test_fixture};

    let _guard = cache_test_lock();
    clear_search_cache();
    let home = tempfile::tempdir().unwrap();
    std::fs::write(home.path().join("fixture-sentinel-file.md"), b"ok").unwrap();

    let hits = with_test_fixture(
        BddFixture {
            home_dir: Some(home.path().to_string_lossy().into_owned()),
            ..BddFixture::default()
        },
        || {
            tokio::task::block_in_place(|| {
                tokio::runtime::Handle::current().block_on(search_files(
                    "fixture-sentinel",
                    10,
                    CancellationToken::new(),
                ))
            })
        },
    );
    assert!(
        hits.iter()
            .any(|item| item.title == "fixture-sentinel-file.md")
    );
    clear_search_cache();
}
