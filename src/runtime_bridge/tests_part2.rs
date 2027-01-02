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
fn disabled_files_summon_falls_back_to_the_empty_state() {
    let _guard = launcher_test_guard();
    let runtime = install();
    queue_plain_summon(
        &runtime,
        &app_ref(21, Some("com.apple.finder"), Some("Finder")),
        false,
    );
    let snapshot = runtime.tokio.block_on(take_pending_summon_async());
    assert!(!snapshot.stale);
    assert!(
        snapshot.query.is_empty(),
        "files off must not browse Finder"
    );
    assert!(snapshot.select_path.is_none());
    assert_ne!(snapshot.trigger_kind, "files");

    queue_plain_summon(
        &runtime,
        &app_ref(22, Some("com.microsoft.VSCode"), Some("Code")),
        false,
    );
    let editor = runtime.tokio.block_on(take_pending_summon_async());
    assert!(!editor.stale);
    assert!(
        editor.query.is_empty(),
        "files off must not browse an editor"
    );
    assert!(editor.select_path.is_none());
}
#[test]
fn typing_during_the_probe_keeps_the_typed_query() {
    let _guard = launcher_test_guard();
    let runtime = install();
    let (tx, rx) = tokio::sync::oneshot::channel();
    let handle = runtime
        .tokio
        .spawn(async move { rx.await.unwrap_or_default() });
    replace_pending(&runtime, PendingSummon::Context(handle));
    let summon = take_pending_summon_async();
    let typed = search_async("notes".to_string());
    let _ = tx.send(SummonContext::default());
    let (summon, typed) = runtime
        .tokio
        .block_on(async { tokio::join!(summon, typed) });
    assert!(
        summon.stale,
        "a probe that loses the race must not paint over typing"
    );
    assert!(!typed.stale);
    assert_eq!(typed.query, "notes");
}
#[cfg(unix)]
#[test]
fn finder_directory_browse_pins_the_selected_file() {
    struct CorePluginRestore<'a> {
        engine: &'a spark_core::SparkEngine,
        id: &'static str,
        previous: bool,
    }
    impl Drop for CorePluginRestore<'_> {
        fn drop(&mut self) {
            self.engine.set_core_plugin_enabled(self.id, self.previous);
        }
    }

    let _guard = launcher_test_guard();
    let runtime = install();
    let _restore_files = CorePluginRestore {
        engine: &runtime.engine,
        id: "files",
        previous: runtime.engine.is_core_plugin_enabled("files"),
    };
    runtime.engine.set_core_plugin_enabled("files", true);
    let root = TestTemp::new("spark-finder-browse");
    std::fs::create_dir(root.path().join("zeta")).unwrap();
    let env = root.path().join(".env");
    std::fs::write(&env, b"secret").unwrap();
    std::fs::write(root.path().join(".other"), b"no").unwrap();
    for index in 0..20 {
        std::fs::write(root.path().join(format!("file-{index:02}.txt")), b"x").unwrap();
    }
    let directory = root.path().to_path_buf();
    let primary = env.clone();
    let extra = root.path().join("zeta");
    let handle = runtime.tokio.spawn(async move {
        Some(ActiveContext {
            provider_id: "finder".to_string(),
            source_app: "Finder".to_string(),
            source_bundle_id: "com.apple.finder".to_string(),
            source_pid: Some(9),
            active_dir: Some(directory),
            selected_files: vec![primary, extra],
        })
    });
    replace_pending(&runtime, PendingSummon::ActiveContext(handle));
    let snapshot = runtime.tokio.block_on(take_pending_summon_async());
    assert_same_dir(&runtime.hub.grep_root(), root.path());
    let active = runtime.hub.active_context_for_test();
    let dir = active.active_dir.expect("summon directory");
    let files = active.selected_files;
    assert_same_dir(&dir, root.path());
    assert_eq!(files.len(), 2);
    assert!(spark_core::files::equivalent_paths(
        files[0].to_str().unwrap(),
        env.to_str().unwrap()
    ));
    assert!(!snapshot.stale);
    assert!(snapshot.query.ends_with('/'));
    assert_eq!(snapshot.trigger_kind, "files");
    assert!(snapshot.items.iter().any(|item| item.title == ".env"));
    assert!(snapshot.items.iter().all(|item| item.title != ".other"));
    let select_path = snapshot.select_path.expect("selected file");
    assert!(spark_core::files::equivalent_paths(
        &select_path,
        env.to_str().unwrap()
    ));
}
#[test]
fn pasteboard_change_count_gates_image_reads() {
    assert!(!pasteboard_image_changed(Some(3), Some(3)));
    assert!(pasteboard_image_changed(Some(3), Some(4)));
    assert!(pasteboard_image_changed(None, Some(1)));
    assert!(!pasteboard_image_changed(Some(1), None));
    assert!(pasteboard_change_count().is_none() || cfg!(target_os = "macos"));
    assert!(clipboard_image_due(Some(3), Some(4), Duration::ZERO));
    assert!(!clipboard_image_due(
        Some(3),
        Some(3),
        Duration::from_secs(3)
    ));
    assert!(!clipboard_image_due(Some(1), None, Duration::from_secs(3)));
    if cfg!(target_os = "macos") {
        assert!(!clipboard_image_due(None, None, CLIPBOARD_IMAGE_FALLBACK));
    } else {
        assert!(!clipboard_image_due(
            None,
            None,
            CLIPBOARD_IMAGE_FALLBACK - Duration::from_millis(1)
        ));
        assert!(clipboard_image_due(None, None, CLIPBOARD_IMAGE_FALLBACK));
    }
}
#[test]
fn new_clipboard_images_keep_path_preview_and_actions() {
    let store = ClipboardStore::open_in_memory().expect("memory clipboard");
    let first =
        record_new_clipboard_image(&store, b"png-one", 12, 8, Some("Notes")).expect("record");
    let (id, path) = first.expect("new image");
    assert!(path.extension().is_some_and(|ext| ext == "png"));
    let duplicate =
        record_new_clipboard_image(&store, b"png-one", 12, 8, Some("Notes")).expect("duplicate");
    assert!(duplicate.is_none());
    let blocked =
        record_new_clipboard_image(&store, b"png-secret", 4, 4, Some("1Password")).expect("pm");
    assert!(blocked.is_none());

    let image = store
        .search("", 10)
        .expect("search")
        .into_iter()
        .find(|item| item.id == format!("clipboard:{id}"))
        .expect("image row");
    assert_eq!(image.icon_key, "clipboard");
    assert_eq!(image.path.as_deref(), Some(path.to_str().unwrap()));
    let mapped = map_item(image);
    assert_eq!(mapped.icon_key, "clipboard");
    assert_eq!(mapped.path, path.to_string_lossy());
    assert!(mapped.preview_text.contains('×'));
    assert_eq!(mapped.primary_action, "open_path");
    assert!(mapped.can_reveal);

    store.update_ocr_text(id, "Hello Spark").expect("ocr");
    let image = store
        .search("Hello", 10)
        .expect("ocr search")
        .into_iter()
        .next()
        .expect("ocr row");
    let mapped = map_item(image);
    assert!(mapped.preview_text.contains("Hello Spark"));
    assert_eq!(mapped.primary_action, "paste_text");
    assert!(mapped.can_reveal);
    assert_eq!(mapped.icon_key, "clipboard");
}
#[test]
fn file_buffer_search_toggle_and_batch_execution() {
    let _guard = launcher_test_guard();
    let runtime = install();
    lock_mutex(&runtime.file_buffer).clear();

    let empty = runtime.tokio.block_on(search_async("buf".to_string()));
    assert!(!empty.stale);
    assert_eq!(empty.trigger_kind, "buffer");
    assert_eq!(empty.trigger_label, "Buffer");
    assert_eq!(empty.trigger_icon_key, "stack");
    assert_eq!(empty.trigger_tone, "orange");
    assert_eq!(empty.buffer_count, 0);
    assert!(
        empty
            .items
            .iter()
            .any(|item| item.id == "file-buffer:empty")
    );

    let spaced = runtime.tokio.block_on(search_async("buf ".to_string()));
    assert_eq!(spaced.trigger_keyword, "buf");
    assert!(
        spaced
            .items
            .iter()
            .any(|item| item.id == "file-buffer:empty")
    );

    let root = TestTemp::new("spark-buffer");
    let notes = root.path().join("notes.txt");
    let other = root.path().join("other.txt");
    std::fs::write(&notes, b"hello").unwrap();
    std::fs::write(&other, b"x").unwrap();

    let (toast, count) = toggle_buffered_path(notes.to_str().unwrap());
    assert_eq!(toast, "Added to buffer (1 files)");
    assert_eq!(count, 1);
    let (toast, count) = toggle_buffered_path(other.to_str().unwrap());
    assert_eq!(toast, "Added to buffer (2 files)");
    assert_eq!(count, 2);
    let (toast, count) = toggle_buffered_path(notes.to_str().unwrap());
    assert_eq!(toast, "Removed from buffer (1 files)");
    assert_eq!(count, 1);
    toggle_buffered_path(notes.to_str().unwrap());

    let missing = root.path().join("gone.txt");
    std::fs::write(&missing, b"z").unwrap();
    toggle_buffered_path(missing.to_str().unwrap());
    std::fs::remove_file(&missing).unwrap();

    let listed = runtime
        .tokio
        .block_on(search_async("buf notes".to_string()));
    assert_eq!(listed.buffer_count, 2);
    assert!(listed.items.iter().any(|item| item.title.contains("Copy")));
    assert!(
        listed
            .items
            .iter()
            .all(|item| item.subtitle.contains("notes.txt"))
    );
    assert!(
        listed
            .items
            .iter()
            .all(|item| item.id != "file-buffer:empty")
    );

    let copy = listed
        .items
        .iter()
        .find(|item| item.id == "file-buffer:copy_absolute_paths")
        .expect("copy action");
    let feedback = runtime.tokio.block_on(activate_async(copy.id.clone()));
    assert!(
        feedback.toast.starts_with("Copied"),
        "copy toast was {}",
        feedback.toast
    );

    let cleared = dispatch_buffer_action(&runtime.file_buffer, "clear_buffer", "").expect("clear");
    assert!(cleared.should_clear_buffer);
    assert!(cleared.toast.unwrap().contains("Cleared"));
    assert_eq!(lock_mutex(&runtime.file_buffer).len(), 0);
    let after = runtime.tokio.block_on(search_async("BUF ".to_string()));
    assert_eq!(after.trigger_kind, "buffer");
    assert_eq!(after.buffer_count, 0);
    assert!(
        after
            .items
            .iter()
            .any(|item| item.id == "file-buffer:empty")
    );
}
#[test]
fn new_trigger_keywords_use_distinct_pills() {
    let _guard = launcher_test_guard();
    let macos = cfg!(target_os = "macos");
    let rows = [
        ("ql", "quicklinks", "Quicklinks", "globe", "blue", true),
        (
            "win",
            "window-switcher",
            "Window Switcher",
            "display",
            "blue",
            true,
        ),
        (
            "menu",
            "menu-bar",
            "Menu Bar Search",
            "command",
            "purple",
            macos,
        ),
        (
            "wm",
            "window-manager",
            "Window Management",
            "display",
            "blue",
            true,
        ),
        ("buf", "buffer", "Buffer", "stack", "orange", true),
    ];
    let mut seen = Vec::new();
    for (keyword, kind, label, icon, tone, enabled_by_default) in rows {
        let pill = lookup_trigger_meta(&format!("{keyword} sample"));
        if !enabled_by_default {
            assert_eq!(pill.kind, "none", "{keyword} is off by default on this OS");
            continue;
        }
        assert_eq!(pill.kind, kind, "{keyword}");
        assert_eq!(pill.label, label, "{keyword}");
        assert_eq!(pill.icon_key, icon, "{keyword}");
        assert_eq!(pill.tone, tone, "{keyword}");
        assert_eq!(pill.keyword, keyword);
        seen.push(kind.to_string());
    }
    seen.sort();
    seen.dedup();
    assert_eq!(seen.len(), if macos { 5 } else { 4 });
}
