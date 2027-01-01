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
fn map_item_keeps_primary_action_and_path_secondaries() {
    let file = map_item(item(
        ItemKind::File,
        ItemAction::OpenPath {
            path: "/tmp/notes.txt".to_string(),
        },
        vec![
            NamedAction {
                id: "reveal".to_string(),
                label: "Reveal in Finder".to_string(),
                shortcut_hint: "Cmd+R".to_string(),
                icon_key: Some("finder".to_string()),
                action: ItemAction::RevealInFinder {
                    path: "/tmp/notes.txt".to_string(),
                },
            },
            NamedAction {
                id: "copy-path".to_string(),
                label: "Copy Path".to_string(),
                shortcut_hint: "Cmd+Shift+C".to_string(),
                icon_key: Some("copy".to_string()),
                action: ItemAction::CopyPath {
                    path: "/tmp/notes.txt".to_string(),
                },
            },
        ],
        Some("/tmp/notes.txt"),
    ));
    assert_eq!(file.kind, "file");
    assert_eq!(file.primary_action, "open_path");
    assert!(file.can_reveal);
    assert!(file.can_copy_path);
    assert_eq!(file.secondary_actions.len(), 2);
    assert_eq!(
        file.secondary_actions[0].tooltip,
        "Reveal in Finder · ⌥1 · Cmd+R"
    );
    assert_eq!(file.secondary_actions[1].id, "copy-path");
    assert_eq!(
        file.secondary_actions[1].tooltip,
        "Copy Path · ⌥2 · Cmd+Shift+C"
    );
    assert!(file.secondary_actions[1].icon_path.is_empty());
    assert!(file.control_kind.is_empty());

    let calc = map_item(item(
        ItemKind::Calculator,
        ItemAction::CopyText {
            text: "4".to_string(),
        },
        Vec::new(),
        None,
    ));
    assert_eq!(calc.primary_action, "copy_text");
    assert!(!calc.can_reveal);
    assert!(!calc.can_copy_path);

    let trigger = map_item(item(
        ItemKind::Plugin,
        ItemAction::CompleteQuery {
            query: "gh ".to_string(),
        },
        Vec::new(),
        None,
    ));
    assert_eq!(trigger.primary_action, "complete_query");
}
#[test]
fn accent_hex_maps_onto_the_eight_pill_tones() {
    assert_eq!(tone_for_accent_hex("#000000"), "neutral");
    assert_eq!(tone_for_accent_hex("#FFFFFF"), "neutral");
    assert_eq!(tone_for_accent_hex("#24292F"), "neutral");
    assert_eq!(tone_for_accent_hex("#EF4444"), "red");
    assert_eq!(tone_for_accent_hex("#F59E0B"), "orange");
    assert_eq!(tone_for_accent_hex("#22C55E"), "green");
    assert_eq!(tone_for_accent_hex("#06B6D4"), "cyan");
    assert_eq!(tone_for_accent_hex("#3B82F6"), "blue");
    assert_eq!(tone_for_accent_hex("#8B5CF6"), "purple");
    assert_eq!(tone_for_accent_hex("#EC4899"), "pink");
    assert_eq!(tone_for_accent_hex("nope"), "neutral");
}
#[test]
fn core_triggers_win_over_plugin_ids_and_aliases_follow_manifests() {
    let alias = spark_core::PluginTriggerMeta {
        plugin_id: "github".to_string(),
        name: "Custom Git".to_string(),
        trigger: "customgh".to_string(),
        icon_key: "scan".to_string(),
        accent_hex: "#EC4899".to_string(),
        placeholder: "Do the thing".to_string(),
        debounce_ms: 0,
    };
    let primary = spark_core::PluginTriggerMeta {
        trigger: "sample".to_string(),
        plugin_id: "sample-tool".to_string(),
        name: "Sample Tool".to_string(),
        ..alias.clone()
    };
    let sample = resolve_trigger("sample notes", &[primary, alias.clone()]);
    assert_eq!(sample.kind, "sample-tool");
    assert_eq!(sample.label, "Sample Tool");
    assert_eq!(sample.icon_key, "scan");
    assert_eq!(sample.tone, "pink");
    assert_eq!(sample.placeholder, "Do the thing");
    let reserved = resolve_trigger("customgh", &[alias]);
    assert_eq!(reserved.kind, "customgh");
    assert_eq!(resolve_trigger("gh tokio", &[]).kind, "github");
    assert_eq!(resolve_trigger("gh tokio", &[]).label, "GitHub");
    assert_eq!(resolve_trigger("youtube clips", &[]).kind, "youtube");
    assert_eq!(resolve_trigger("f", &[]).kind, "none");
    assert_eq!(resolve_trigger("f notes", &[]).kind, "files");
    assert_eq!(resolve_trigger("~/src", &[]).keyword, "~");
    assert_eq!(resolve_trigger("/tmp", &[]).icon_key, "folder");
    assert_eq!(resolve_trigger("cb", &[]).label, "Clipboard");
    assert_eq!(resolve_trigger("buf", &[]).tone, "orange");
}
#[test]
fn browser_history_keyword_uses_the_history_pill() {
    let _guard = launcher_test_guard();
    let pill = lookup_trigger_meta("hist notes");
    assert_eq!(pill.kind, "browser-history");
    assert_eq!(pill.label, "Browser History");
    assert_eq!(pill.icon_key, "globe");
    assert_eq!(pill.tone, tone_for_accent_hex("#64D2FF"));
    assert_eq!(pill.keyword, "hist");
}
#[cfg(unix)]
#[test]
fn resolved_grep_directory_follows_real_browse_targets() {
    let root = TestTemp::new("spark-grep-resolve");
    std::fs::create_dir_all(root.path().join("nested")).unwrap();
    let note = root.path().join("nested").join("note.txt");
    std::fs::write(&note, b"hi").unwrap();

    let nested = resolved_grep_directory(&directory_browse_query(&root.path().join("nested")))
        .expect("directory browse");
    assert_same_dir(&nested, &root.path().join("nested"));

    let file = resolved_grep_directory(&note.to_string_lossy()).expect("file parent");
    assert_same_dir(&file, &root.path().join("nested"));
    assert!(resolved_grep_directory("rg notes").is_none());
    assert!(resolved_grep_directory("notes").is_none());
    assert!(resolved_grep_directory("/this/spark/grep/root/does/not/exist/").is_none());
}
#[cfg(unix)]
#[test]
fn browsing_a_directory_updates_live_grep_root() {
    let _guard = launcher_test_guard();
    let runtime = install();
    let root = TestTemp::new("spark-grep-pin");
    std::fs::write(root.path().join("marker.txt"), b"spark-marker").unwrap();
    let snapshot = runtime
        .tokio
        .block_on(search_async(directory_browse_query(root.path())));
    assert!(!snapshot.stale);
    assert_same_dir(&runtime.hub.grep_root(), root.path());
    let pinned = runtime.hub.grep_root();

    let notes = runtime.tokio.block_on(search_async("notes".to_string()));
    assert!(!notes.stale);
    assert_eq!(runtime.hub.grep_root(), pinned);

    let grep = runtime
        .tokio
        .block_on(search_async("rg spark-marker".to_string()));
    assert!(!grep.stale);
    assert_eq!(runtime.hub.grep_root(), pinned);
    let active = runtime.hub.active_context_for_test();
    let dir = active.active_dir.expect("browse directory");
    let files = active.selected_files;
    assert_same_dir(&dir, root.path());
    assert!(files.is_empty(), "a directory browse clears the selection");

    let marker = root.path().join("marker.txt");
    let selected = runtime
        .tokio
        .block_on(search_async(marker.to_string_lossy().into_owned()));
    assert!(!selected.stale);
    let active = runtime.hub.active_context_for_test();
    let dir = active.active_dir.expect("file parent");
    let files = active.selected_files;
    assert_same_dir(&dir, root.path());
    assert_eq!(files, vec![marker]);
}
#[test]
fn context_provider_summon_plan_covers_finder_terminals_and_editors() {
    let finder = app_ref(11, Some("com.apple.finder"), Some("Finder"));
    let ghostty = app_ref(12, Some("com.mitchellh.ghostty"), Some("Ghostty"));
    let terminal = app_ref(13, Some("com.apple.Terminal"), None);
    let vscode = app_ref(14, Some("com.microsoft.VSCode"), Some("Code"));
    let cursor = app_ref(15, None, Some("Cursor"));
    let zed = app_ref(16, Some("dev.zed.Zed"), Some("Zed"));
    let safari = app_ref(17, Some("com.apple.Safari"), Some("Safari"));
    let registry = ContextProviderRegistry::with_defaults();
    assert_eq!(registry.matching_provider_id(&finder), Some("finder"));
    assert_eq!(registry.matching_provider_id(&ghostty), Some("terminal"));
    assert_eq!(registry.matching_provider_id(&vscode), Some("editor"));
    for app in [&finder, &ghostty, &terminal, &vscode, &cursor, &zed] {
        assert_eq!(
            plan_plain_summon(app, true, false),
            PlainSummonPlan::ActiveContext
        );
        assert_eq!(plan_plain_summon(app, false, false), PlainSummonPlan::Empty);
    }
    assert_eq!(
        plan_plain_summon(&safari, true, false),
        PlainSummonPlan::Context
    );
    assert_eq!(
        plan_plain_summon(&safari, false, false),
        PlainSummonPlan::Context
    );
    let plugin_only = app_ref(18, Some("com.example.NewTerm"), Some("NewTerm"));
    assert_eq!(
        plan_plain_summon(&plugin_only, true, false),
        PlainSummonPlan::Context
    );
    assert_eq!(
        plan_plain_summon(&plugin_only, true, true),
        PlainSummonPlan::ActiveContext,
        "a plugin [provides.context_provider] claim routes to the active-context probe"
    );
    assert_eq!(
        plan_plain_summon(&plugin_only, false, true),
        PlainSummonPlan::Empty
    );
    assert!(spark_cap_browser::is_supported_browser(
        safari.bundle_id.as_deref(),
        safari.name.as_deref(),
    ));
    assert!(!spark_cap_browser::is_supported_browser(
        finder.bundle_id.as_deref(),
        finder.name.as_deref(),
    ));
    assert!(
        browser_summon_target(Some(&crate::window_focus::FrontmostApp {
            pid: 17,
            bundle_id: safari.bundle_id.clone(),
            name: safari.name.clone(),
        }))
        .is_some()
    );
    assert!(
        browser_summon_target(Some(&crate::window_focus::FrontmostApp {
            pid: 11,
            bundle_id: finder.bundle_id.clone(),
            name: finder.name.clone(),
        }))
        .is_none()
    );

    let spark_pid = std::process::id() as i32;
    let spark = crate::window_focus::FrontmostApp {
        pid: spark_pid,
        bundle_id: Some("dev.draki.spark".to_string()),
        name: Some("Spark".to_string()),
    };
    assert!(crate::window_focus::external_frontmost(Some(spark), spark_pid).is_none());
    let ignored = frontmost_app_ref(None);
    assert!(ignored.pid.is_none());
}
#[test]
fn multi_select_context_pins_the_primary_file_and_keeps_every_path() {
    let ctx = ActiveContext {
        provider_id: "finder".to_string(),
        source_app: "Finder".to_string(),
        source_bundle_id: "com.apple.finder".to_string(),
        source_pid: Some(4),
        active_dir: Some(PathBuf::from("/Users/me/Docs")),
        selected_files: vec![
            PathBuf::from("/Users/me/Docs/a.txt"),
            PathBuf::from("/Users/me/Docs/b.txt"),
        ],
    };
    let navigation = active_context_navigation(&ctx);
    assert_eq!(navigation.directory, Some(PathBuf::from("/Users/me/Docs")));
    assert_eq!(navigation.selected_files.len(), 2);
    assert_eq!(
        navigation.select_path.as_deref(),
        Some("/Users/me/Docs/a.txt")
    );
    assert_eq!(navigation.query, "/Users/me/Docs/");

    let terminal = ActiveContext {
        provider_id: "terminal".to_string(),
        source_app: "Ghostty".to_string(),
        source_bundle_id: "com.mitchellh.ghostty".to_string(),
        source_pid: Some(8),
        active_dir: Some(PathBuf::from("/Users/me/proj")),
        selected_files: Vec::new(),
    };
    let navigation = active_context_navigation(&terminal);
    assert_eq!(navigation.query, "/Users/me/proj/");
    assert!(navigation.select_path.is_none());
    assert!(navigation.selected_files.is_empty());
}
#[test]
fn directory_browse_query_keeps_a_trailing_slash() {
    assert_eq!(directory_browse_query(Path::new("/")), "/");
    assert_eq!(directory_browse_query(Path::new("/tmp/docs")), "/tmp/docs/");
    let home = dirs::home_dir().expect("home");
    assert_eq!(directory_browse_query(&home), "~/");
    let nested = home.join("Documents");
    let query = directory_browse_query(&nested);
    assert!(query.starts_with("~/"));
    assert!(query.ends_with('/'));
}
#[test]
fn explicit_trigger_overrides_a_queued_finder_probe() {
    let _guard = launcher_test_guard();
    let runtime = install();
    let (tx, rx) = tokio::sync::oneshot::channel();
    let handle = runtime.tokio.spawn(async move {
        let _ = rx.await;
        Some(ActiveContext {
            provider_id: "finder".to_string(),
            source_app: "Finder".to_string(),
            source_bundle_id: "com.apple.finder".to_string(),
            source_pid: Some(1),
            active_dir: Some(PathBuf::from("/tmp")),
            selected_files: vec![PathBuf::from("/tmp/notes.txt")],
        })
    });
    replace_pending(&runtime, PendingSummon::ActiveContext(handle));
    summon_with_trigger("cb ");
    let snapshot = runtime.tokio.block_on(async {
        tokio::time::timeout(Duration::from_secs(8), take_pending_summon_async())
            .await
            .expect("explicit trigger must not wait on context probe")
    });
    assert!(!snapshot.stale);
    assert_eq!(snapshot.query, "cb ");
    assert!(snapshot.select_path.is_none());
    let _ = tx.send(());
}
