#![allow(unused_imports)]
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};

use super::tests_support::*;
use super::*;
use crate::model::ItemAction;

#[test]
fn batch_items_render_plugin_actions() {
    let dir = tempfile::tempdir().unwrap();
    let buffer = FileBuffer::new();
    assert!(buffer.batch_items(None, true).is_empty());
    let names = ["a.txt", "b.txt", "c.txt"];
    for name in names {
        let path = dir.path().join(name);
        touch(&path, b"x");
        assert!(matches!(buffer.add(path), BufferChange::Added(_)));
    }
    let target = dir.path().join("out");
    let items = buffer.batch_items(Some(&target), true);
    let titles = items
        .iter()
        .map(|item| item.title.as_str())
        .collect::<Vec<_>>();
    assert_eq!(
        titles,
        vec![
            "Copy 3 Paths",
            "Copy 3 Short Paths",
            "Open 3 Files",
            "Open 3 Files in VS Code",
            "Reveal 3 Files in Finder",
            "Compress 3 Files to Zip",
            "Copy 3 Files to out",
            "Move 3 Files to out",
            "Move 3 Files to Trash",
            "Clear Buffer (3 files)",
        ]
    );
    assert_eq!(items[0].subtitle, "a.txt, b.txt, c.txt");
    assert!(items.windows(2).all(|pair| pair[0].score > pair[1].score));
    for item in &items {
        match &item.primary_action {
            ItemAction::ExecutePlugin {
                plugin_id,
                action_id,
                payload,
            } => {
                assert_eq!(plugin_id, FILE_BUFFER_PLUGIN_ID);
                assert_eq!(item.id, format!("{FILE_BUFFER_PLUGIN_ID}:{action_id}"));
                assert_eq!(item.kind, ItemKind::Plugin);
                let action = parse_batch_action(action_id, payload).unwrap();
                assert_eq!(action.action_id(), action_id.as_str());
            }
            other => panic!("expected plugin action, got {other:?}"),
        }
    }
    let zip = parse_batch_action("archive_zip", payload_of(&items[5])).unwrap();
    assert_eq!(
        zip,
        BatchAction::ArchiveZip {
            destination_dir: target.clone(),
            archive_name: None,
        }
    );
    let vscode = parse_batch_action("open_all_in_app", payload_of(&items[3])).unwrap();
    assert_eq!(
        vscode,
        BatchAction::OpenAllInApp {
            app: VS_CODE_APP_NAME.to_string(),
        }
    );

    let plain = buffer.batch_items(None, false);
    let plain_titles = plain
        .iter()
        .map(|item| item.title.as_str())
        .collect::<Vec<_>>();
    assert_eq!(
        plain_titles,
        vec![
            "Copy 3 Paths",
            "Copy 3 Short Paths",
            "Open 3 Files",
            "Reveal 3 Files in Finder",
            "Compress 3 Files to Zip",
            "Move 3 Files to Trash",
            "Clear Buffer (3 files)",
        ]
    );
    let parent_zip = parse_batch_action("archive_zip", payload_of(&plain[4])).unwrap();
    assert_eq!(
        parent_zip,
        BatchAction::ArchiveZip {
            destination_dir: dir.path().to_path_buf(),
            archive_name: None,
        }
    );

    let one = FileBuffer::new();
    let note = dir.path().join("note.txt");
    touch(&note, b"n");
    assert!(matches!(one.add(note), BufferChange::Added(1)));
    let singular = one
        .batch_items(None, true)
        .into_iter()
        .map(|item| item.title)
        .collect::<Vec<_>>();
    assert_eq!(
        singular,
        vec![
            "Copy 1 Path".to_string(),
            "Copy 1 Short Path".to_string(),
            "Open 1 File".to_string(),
            "Open 1 File in VS Code".to_string(),
            "Reveal 1 File in Finder".to_string(),
            "Compress 1 File to Zip".to_string(),
            "Move 1 File to Trash".to_string(),
            "Clear Buffer (1 file)".to_string(),
        ]
    );
}

#[test]
fn file_summary_lists_the_first_three_names() {
    let paths = vec![
        PathBuf::from("/tmp/a.txt"),
        PathBuf::from("/tmp/b.txt"),
        PathBuf::from("/tmp/c.txt"),
        PathBuf::from("/tmp/d.txt"),
    ];
    assert_eq!(file_summary(&paths), "a.txt, b.txt, c.txt, and 1 more");
}

#[test]
fn batch_actions_round_trip_through_action_id() {
    let actions = [
        BatchAction::CopyAbsolutePaths,
        BatchAction::CopyShortPaths,
        BatchAction::OpenAll,
        BatchAction::OpenAllInApp {
            app: "Visual Studio Code".to_string(),
        },
        BatchAction::RevealAllInFinder,
        BatchAction::ArchiveZip {
            destination_dir: PathBuf::from("/tmp/out"),
            archive_name: Some("Spark Archive.zip".to_string()),
        },
        BatchAction::CopyToDir {
            destination_dir: PathBuf::from("/tmp/out"),
        },
        BatchAction::MoveToDir {
            destination_dir: PathBuf::from("/tmp/out"),
        },
        BatchAction::MoveToTrash,
        BatchAction::ClearBuffer,
    ];
    for action in actions {
        let payload = action.to_payload();
        let value: serde_json::Value = serde_json::from_str(&payload).unwrap();
        assert_eq!(value["type"], action.action_id());
        assert_eq!(
            parse_batch_action(action.action_id(), &payload).unwrap(),
            action
        );
    }
    assert_eq!(
        parse_batch_action("move_to_trash", "").unwrap(),
        BatchAction::MoveToTrash
    );
    assert_eq!(
        parse_batch_action("trash", "").unwrap(),
        BatchAction::MoveToTrash
    );
    assert_eq!(
        parse_batch_action("clear_buffer", "").unwrap(),
        BatchAction::ClearBuffer
    );
    assert!(parse_batch_action("archive_zip", "").is_err());
    let payload = BatchAction::OpenAll.to_payload();
    assert!(parse_batch_action("clear_buffer", &payload).is_err());
}

#[test]
fn open_commands_are_argv_not_a_shell_string() {
    let path = PathBuf::from("/tmp/My File.txt");
    assert_eq!(
        open_all_args(std::slice::from_ref(&path)),
        vec![OsString::from("--"), OsString::from("/tmp/My File.txt")]
    );
    assert_eq!(
        open_in_app_args("Visual Studio Code", std::slice::from_ref(&path)),
        vec![
            OsString::from("-a"),
            OsString::from("Visual Studio Code"),
            OsString::from("--"),
            OsString::from("/tmp/My File.txt"),
        ]
    );
    assert_eq!(
        reveal_args(&[path]),
        vec![
            OsString::from("-R"),
            OsString::from("--"),
            OsString::from("/tmp/My File.txt"),
        ]
    );
}
