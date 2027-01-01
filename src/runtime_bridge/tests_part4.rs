#![allow(unused_imports)]
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use spark_core::{
    ActiveContext, ClipboardStore, ContextProviderRegistry, ControlChoice, FilePreview,
    FrontmostAppRef, ItemAction, ItemControl, ItemKind, NamedAction, PluginActionOutcome,
    SearchItem, SummonContext, TriggerBadge,
};

use super::activate::*;
use super::browse::*;
use super::buffer::*;
use super::catalog::*;
use super::clipboard::*;
use super::launcher::*;
use super::mapping::*;
use super::pasteboard::*;
use super::plugin_actions::*;
use super::preview::*;
use super::runtime::*;
use super::search::*;
use super::summon::*;
use super::tests_support::*;
use super::triggers::*;
use super::types::*;
#[test]
fn quick_look_file_ignores_non_files_and_records_real_paths() {
    let _guard = launcher_test_guard();
    let _ = take_quick_look_log();
    assert!(!quick_look_file(""));
    assert!(!quick_look_file("   "));
    let missing_root = TestTemp::new("spark-missing-ql");
    let missing = missing_root.path().join("absent.txt");
    assert!(!quick_look_file(&missing.to_string_lossy()));
    let dir = TestTemp::new("spark-ql-dir");
    assert!(!quick_look_file(&dir.path().to_string_lossy()));
    assert!(take_quick_look_log().is_empty());

    let file = dir.path().join("notes.txt");
    std::fs::write(&file, b"hi").unwrap();
    assert!(quick_look_file(&file.to_string_lossy()));
    let logged = take_quick_look_log();
    assert_eq!(logged.len(), 1);
    assert!(logged[0].ends_with("notes.txt"));
}
#[test]
fn secondary_slot_reentry_guard_is_400ms_per_slot() {
    let _guard = launcher_test_guard();
    reset_secondary_slot_guard();
    let start = std::time::Instant::now();
    assert!(claim_secondary_slot_at(0, start));
    assert!(!claim_secondary_slot_at(
        0,
        start + Duration::from_millis(399)
    ));
    assert!(claim_secondary_slot_at(
        1,
        start + Duration::from_millis(10)
    ));
    assert!(!claim_secondary_slot_at(
        1,
        start + Duration::from_millis(409)
    ));
    assert!(claim_secondary_slot_at(
        1,
        start + Duration::from_millis(410)
    ));
    assert!(claim_secondary_slot_at(
        0,
        start + Duration::from_millis(410)
    ));
    reset_secondary_slot_guard();
}
#[test]
fn open_with_app_argv_uses_open_or_the_binary_and_never_a_shell() {
    let name = open_with_app_argv("Terminal", "/tmp/notes.txt");
    let bundle = open_with_app_argv(
        "/System/Applications/Utilities/Terminal.app",
        "/tmp/notes.txt",
    );
    let binary = open_with_app_argv("/usr/local/bin/code", "/tmp/notes.txt");
    for program in [&name.program, &bundle.program, &binary.program] {
        assert_ne!(program, "sh");
        assert_ne!(program, "/bin/sh");
        assert_ne!(program, "/bin/bash");
        assert_ne!(program, "cmd");
        assert_ne!(program, "powershell");
    }
    if cfg!(target_os = "macos") {
        assert_eq!(name.program, "/usr/bin/open");
        assert_eq!(
            name.args,
            ["/usr/bin/open", "-a", "Terminal", "--", "/tmp/notes.txt"][1..]
                .iter()
                .map(|part| (*part).to_string())
                .collect::<Vec<_>>()
        );
        assert_eq!(
            name.args,
            vec![
                "-a".to_string(),
                "Terminal".to_string(),
                "--".to_string(),
                "/tmp/notes.txt".to_string()
            ]
        );
        assert_eq!(bundle.program, "/usr/bin/open");
        assert_eq!(
            bundle.args[1],
            "/System/Applications/Utilities/Terminal.app"
        );
        assert_eq!(binary.program, "/usr/local/bin/code");
        assert_eq!(binary.args, vec!["/tmp/notes.txt".to_string()]);
    } else {
        assert_eq!(name.program, "Terminal");
        assert_eq!(name.args, vec!["/tmp/notes.txt".to_string()]);
        assert_eq!(
            bundle.program,
            "/System/Applications/Utilities/Terminal.app"
        );
        assert_eq!(bundle.args, vec!["/tmp/notes.txt".to_string()]);
        assert_eq!(binary.program, "/usr/local/bin/code");
    }
}
#[test]
fn copy_toasts_follow_the_named_secondary_id() {
    assert_eq!(
        copy_toast(Some("copy-path"), "~/notes", false),
        "Copied path: ~/notes"
    );
    assert_eq!(
        copy_toast(Some("copy-absolute-path"), "/tmp/notes", true),
        "Copied absolute path: /tmp/notes"
    );
    assert_eq!(
        copy_toast(Some("copy-name"), "notes.txt", false),
        "Copied filename: notes.txt"
    );
    assert_eq!(copy_toast(None, "4", false), "Copied");
    assert_eq!(
        copy_toast(None, "/tmp/notes", true),
        "Copied path: /tmp/notes"
    );
}
#[test]
fn secondary_projection_keeps_five_slots_and_flattens_choices() {
    let actions = (0..6)
        .map(|index| NamedAction {
            id: format!("slot-{index}"),
            label: format!("Action {index}"),
            shortcut_hint: String::new(),
            icon_key: None,
            action: ItemAction::CopyText {
                text: index.to_string(),
            },
        })
        .collect();
    let mut row = item(
        ItemKind::SystemSetting,
        ItemAction::CopyText {
            text: "primary".to_string(),
        },
        actions,
        None,
    );
    row.control = Some(ItemControl::Choices {
        selected: "bottom".to_string(),
        options: vec![ControlChoice {
            value: "bottom".to_string(),
            label: "Bottom".to_string(),
            action: ItemAction::CopyText {
                text: "bottom".to_string(),
            },
        }],
    });
    let mapped = map_item(row);
    assert_eq!(mapped.secondary_actions.len(), 5);
    assert_eq!(mapped.secondary_actions[0].tooltip, "Action 0 · ⌥1");
    assert_eq!(mapped.secondary_actions[4].tooltip, "Action 4 · ⌥5");
    assert_eq!(mapped.control_kind, "choices");
    assert_eq!(mapped.control_value, "bottom");
    assert_eq!(mapped.control_options[0].label, "Bottom");
    assert!(!mapped.control_checked);
}
#[test]
fn dock_and_finder_actions_are_the_only_focus_guards() {
    assert!(restarts_dock_or_finder(
        "os-system",
        "direct:dock-autohide",
        "ignored"
    ));
    assert!(restarts_dock_or_finder(
        "os-system",
        "direct:finder-desktop",
        ""
    ));
    assert!(restarts_dock_or_finder(
        "os-system",
        "apply",
        "dock position"
    ));
    assert!(restarts_dock_or_finder(
        "os-system",
        "apply",
        "finder hidden"
    ));
    assert!(!restarts_dock_or_finder(
        "os-system",
        "direct:dark-mode",
        "appearance"
    ));
    assert!(!restarts_dock_or_finder(
        "snippets",
        "direct:dock-autohide",
        "dock"
    ));
}
#[test]
fn activate_secondary_reentry_swallows_the_same_slot() {
    let _guard = launcher_test_guard();
    reset_secondary_slot_guard();
    let runtime = install();
    let row = item(
        ItemKind::File,
        ItemAction::OpenPath {
            path: "/tmp/notes.txt".to_string(),
        },
        vec![
            NamedAction {
                id: "copy-name".to_string(),
                label: "Copy Name".to_string(),
                shortcut_hint: String::new(),
                icon_key: Some("filename".to_string()),
                action: ItemAction::CopyText {
                    text: "notes.txt".to_string(),
                },
            },
            NamedAction {
                id: "copy-path".to_string(),
                label: "Copy Path".to_string(),
                shortcut_hint: String::new(),
                icon_key: Some("copy".to_string()),
                action: ItemAction::CopyText {
                    text: "~/notes.txt".to_string(),
                },
            },
        ],
        Some("/tmp/notes.txt"),
    );
    seed_latest(&runtime, "", vec![row]);
    let first = runtime
        .tokio
        .block_on(activate_secondary_async("id".to_string(), 0));
    let repeat = runtime
        .tokio
        .block_on(activate_secondary_async("id".to_string(), 0));
    assert!(
        first.toast.starts_with("Copied filename:"),
        "{}",
        first.toast
    );
    assert!(repeat.toast.is_empty(), "{}", repeat.toast);
    reset_secondary_slot_guard();
    let other = runtime
        .tokio
        .block_on(activate_secondary_async("id".to_string(), 1));
    assert!(other.toast.starts_with("Copied path:"), "{}", other.toast);
    reset_secondary_slot_guard();
}
