use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

#[cfg(test)]
use spark_core::ClipboardStore;
use spark_core::file_buffer::{self, BufferToggle, FileBuffer};
use spark_core::{ItemAction, ItemKind, SearchItem};

#[cfg(test)]
use super::activate::activate_async;
#[cfg(test)]
use super::browse::{directory_browse_query, launcher_test_guard};
use super::browse::{expand_browse_path, resolved_grep_directory};
#[cfg(test)]
use super::launcher::{install, toggle_buffered_path};
use super::runtime::RUNTIME;
#[cfg(test)]
use super::search::search_async;
#[cfg(test)]
use super::tests_support::TestTemp;
use super::triggers::lock_mutex;
use super::types::CLIPBOARD_IMAGE_FALLBACK;

#[cfg(all(target_os = "windows", not(test)))]
#[link(name = "user32")]
unsafe extern "system" {
    fn GetClipboardSequenceNumber() -> u32;
}

pub(in crate::runtime_bridge) struct BufferQuery<'a> {
    pub(in crate::runtime_bridge) keyword: &'a str,
    pub(in crate::runtime_bridge) filter: &'a str,
}
pub(in crate::runtime_bridge) fn parse_buffer_query(query: &str) -> Option<BufferQuery<'_>> {
    let trimmed = query.trim_start();
    if trimmed.is_empty() {
        return None;
    }
    let (head, rest) = trimmed
        .split_once(char::is_whitespace)
        .unwrap_or((trimmed, ""));
    if !head.eq_ignore_ascii_case("buf") {
        return None;
    }
    Some(BufferQuery {
        keyword: head,
        filter: rest.trim(),
    })
}
pub(in crate::runtime_bridge) fn buffer_toggle_toast(change: BufferToggle) -> String {
    match change {
        BufferToggle::Added(count) => format!("Added to buffer ({count} files)"),
        BufferToggle::Removed(count) => format!("Removed from buffer ({count} files)"),
        BufferToggle::Full(count) => format!("Buffer full ({count} files)"),
    }
}
pub(in crate::runtime_bridge) fn resolve_buffer_target_dir(
    active_dir: Option<PathBuf>,
    fallback_browse_query: Option<&str>,
) -> Option<PathBuf> {
    if let Some(raw) = active_dir
        && !raw.as_os_str().is_empty()
    {
        let expanded = expand_browse_path(&raw.to_string_lossy());
        if expanded.is_dir() {
            return Some(expanded);
        }
        if expanded.is_file()
            && let Some(parent) = expanded.parent()
            && parent.is_dir()
        {
            return Some(parent.to_path_buf());
        }
    }
    fallback_browse_query.and_then(resolved_grep_directory)
}
pub(in crate::runtime_bridge) fn current_buffer_target_dir() -> Option<PathBuf> {
    let runtime = RUNTIME.get()?;
    if let Some(dir) = resolve_buffer_target_dir(runtime.hub.active_dir(), None) {
        return Some(dir);
    }
    let latest_query = lock_mutex(&runtime.latest).query.clone();
    resolve_buffer_target_dir(None, Some(&latest_query))
}
pub(in crate::runtime_bridge) fn buffer_result_items(
    buffer: &FileBuffer,
    filter: &str,
    vscode: bool,
) -> Vec<SearchItem> {
    let target_dir = current_buffer_target_dir();
    buffer_result_items_for_dir(buffer, filter, target_dir.as_deref(), vscode)
}
pub(in crate::runtime_bridge) fn buffer_result_items_for_dir(
    buffer: &FileBuffer,
    filter: &str,
    target_dir: Option<&Path>,
    vscode: bool,
) -> Vec<SearchItem> {
    buffer.prune_missing();
    if buffer.is_empty() {
        return vec![buffer_notice_item(
            "empty",
            "File buffer is empty",
            "Select a file or folder and press Cmd+Shift+B",
        )];
    }
    let mut items = buffer.batch_items(target_dir, vscode);
    let filter = filter.trim();
    if !filter.is_empty() {
        let needle = filter.to_ascii_lowercase();
        items.retain(|item| {
            item.title.to_ascii_lowercase().contains(&needle)
                || item.subtitle.to_ascii_lowercase().contains(&needle)
        });
        if items.is_empty() {
            return vec![buffer_notice_item(
                "no_match",
                "No buffered files match",
                filter,
            )];
        }
    }
    items
}
pub(in crate::runtime_bridge) fn buffer_notice_item(
    action_id: &str,
    title: &str,
    subtitle: &str,
) -> SearchItem {
    SearchItem {
        id: format!("{}:{action_id}", file_buffer::FILE_BUFFER_PLUGIN_ID),
        title: title.to_string(),
        subtitle: subtitle.to_string(),
        kind: ItemKind::Plugin,
        icon_key: "folder".to_string(),
        path: None,
        preview_text: Some(subtitle.to_string()),
        badge: Some("Buffer".to_string()),
        autocomplete: None,
        score: 0,
        primary_action: ItemAction::ExecutePlugin {
            plugin_id: file_buffer::FILE_BUFFER_PLUGIN_ID.to_string(),
            action_id: action_id.to_string(),
            payload: String::new(),
        },
        secondary_actions: Vec::new(),
        control: None,
    }
}
pub(in crate::runtime_bridge) fn vscode_available() -> bool {
    [
        "/Applications/Visual Studio Code.app",
        "/Applications/Visual Studio Code - Insiders.app",
        "/usr/bin/code",
        "/snap/bin/code",
    ]
    .iter()
    .any(|path| Path::new(path).exists())
        || std::env::var_os("LOCALAPPDATA").is_some_and(|local| {
            Path::new(&local)
                .join("Programs")
                .join("Microsoft VS Code")
                .join("Code.exe")
                .is_file()
        })
}
pub(in crate::runtime_bridge) fn dispatch_buffer_action(
    buffer: &Mutex<FileBuffer>,
    action_id: &str,
    payload: &str,
) -> anyhow::Result<file_buffer::BatchOutcome> {
    let action = file_buffer::parse_batch_action(action_id, payload)?;
    let paths = {
        let guard = lock_mutex(buffer);
        guard.prune_missing();
        guard.paths()
    };
    let outcome = file_buffer::execute_batch_action(&paths, action)?;
    if outcome.should_clear_buffer {
        lock_mutex(buffer).clear();
    }
    Ok(outcome)
}
#[cfg(test)]
pub(in crate::runtime_bridge) fn record_new_clipboard_image(
    store: &ClipboardStore,
    png_bytes: &[u8],
    width: u32,
    height: u32,
    source_app: Option<&str>,
) -> anyhow::Result<Option<(i64, PathBuf)>> {
    let before = store.count()?;
    let Some(id) = store.record_image(png_bytes, width, height, source_app, None)? else {
        return Ok(None);
    };
    if store.count()? <= before {
        return Ok(None);
    }
    let needle = format!("clipboard:{id}");
    let path = store
        .search("", 1_000)?
        .into_iter()
        .find(|item| item.id == needle)
        .and_then(|item| item.path)
        .filter(|path| !path.is_empty())
        .map(PathBuf::from);
    Ok(path.map(|path| (id, path)))
}
pub(in crate::runtime_bridge) fn pasteboard_image_changed(
    previous: Option<isize>,
    current: Option<isize>,
) -> bool {
    match current {
        Some(next) => previous != Some(next),
        None => false,
    }
}
#[cfg(any(target_os = "windows", test))]
pub(in crate::runtime_bridge) fn clipboard_sequence_change_count(seq: u32) -> Option<isize> {
    (seq != 0).then_some(seq as isize)
}
#[cfg(all(target_os = "windows", not(test)))]
pub(in crate::runtime_bridge) fn windows_clipboard_sequence_number() -> Option<isize> {
    clipboard_sequence_change_count(unsafe { GetClipboardSequenceNumber() })
}
/// macOS (`NSPasteboard::changeCount`) and Windows (`GetClipboardSequenceNumber`) read images
/// only when the OS clipboard sequence advances. Linux has no zero-overhead sequence counter,
/// so the watcher polls on a calm cadence and `ClipboardStore::record_image` drops duplicates.
pub(in crate::runtime_bridge) fn clipboard_image_due(
    previous: Option<isize>,
    current: Option<isize>,
    since_last: Duration,
) -> bool {
    if pasteboard_image_changed(previous, current) {
        return true;
    }
    !cfg!(target_os = "macos")
        && previous.is_none()
        && current.is_none()
        && since_last >= CLIPBOARD_IMAGE_FALLBACK
}
pub(in crate::runtime_bridge) fn pasteboard_change_count() -> Option<isize> {
    #[cfg(target_os = "macos")]
    {
        super::pasteboard::macos_pasteboard::change_count()
    }
    #[cfg(all(target_os = "windows", not(test)))]
    {
        windows_clipboard_sequence_number()
    }
    #[cfg(any(
        not(any(target_os = "macos", target_os = "windows")),
        all(target_os = "windows", test)
    ))]
    {
        None
    }
}

#[cfg(test)]
mod buffer_sequence_tests {
    use std::time::Duration;

    use super::{
        CLIPBOARD_IMAGE_FALLBACK, clipboard_image_due, clipboard_sequence_change_count,
        pasteboard_image_changed,
    };

    #[test]
    fn windows_clipboard_sequence_maps_nonzero_ticks_and_gates_image_reads() {
        assert_eq!(clipboard_sequence_change_count(0), None);
        assert_eq!(clipboard_sequence_change_count(1), Some(1));
        assert_eq!(clipboard_sequence_change_count(42), Some(42));

        let s1 = clipboard_sequence_change_count(101);
        let s2 = clipboard_sequence_change_count(102);
        assert!(!pasteboard_image_changed(s1, s1));
        assert!(pasteboard_image_changed(s1, s2));
        assert!(!clipboard_image_due(s1, s1, CLIPBOARD_IMAGE_FALLBACK * 2));
        assert!(clipboard_image_due(s1, s2, Duration::ZERO));
    }

    #[test]
    fn dispatch_buffer_action_releases_lock_and_clears_when_requested() {
        use spark_core::file_buffer::{BufferChange, FileBuffer};
        use std::sync::Mutex;

        let dir = std::env::temp_dir().join(format!(
            "spark-runtime-buffer-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("queued.txt");
        std::fs::write(&file, b"ok").unwrap();

        let buffer = Mutex::new(FileBuffer::new());
        assert!(matches!(
            buffer.lock().unwrap().add(file.clone()),
            BufferChange::Added(1)
        ));

        let copied = super::dispatch_buffer_action(&buffer, "copy_absolute_paths", "").unwrap();
        assert_eq!(
            copied.copy_text.as_deref(),
            Some(file.to_string_lossy().as_ref())
        );
        assert_eq!(buffer.lock().unwrap().len(), 1);

        let cleared = super::dispatch_buffer_action(&buffer, "clear_buffer", "").unwrap();
        assert!(cleared.should_clear_buffer);
        assert!(buffer.lock().unwrap().is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn buffer_search_propagates_active_directory_and_executes_copy_and_move() {
        let _guard = super::launcher_test_guard();
        let runtime = super::install();
        super::lock_mutex(&runtime.file_buffer).clear();
        runtime.hub.set_active_context(None, Vec::new());
        super::lock_mutex(&runtime.latest).query.clear();

        let root = super::TestTemp::new("spark-buf-active-dir");
        let (src_dir, dest_dir) = (
            root.path().join("src_items"),
            root.path().join("target_box"),
        );
        std::fs::create_dir_all(&src_dir).unwrap();
        std::fs::create_dir_all(&dest_dir).unwrap();
        let (f1, f2) = (src_dir.join("alpha.txt"), src_dir.join("beta.txt"));
        std::fs::write(&f1, b"a").unwrap();
        std::fs::write(&f2, b"b").unwrap();

        assert_eq!(super::resolve_buffer_target_dir(None, None), None);
        assert_eq!(
            super::resolve_buffer_target_dir(Some(root.path().join("missing")), None),
            None
        );
        assert_eq!(
            super::resolve_buffer_target_dir(Some(f1.clone()), None),
            Some(src_dir)
        );
        let browse_q = super::directory_browse_query(&dest_dir);
        assert_eq!(
            super::resolve_buffer_target_dir(None, Some(&browse_q)),
            Some(dest_dir.clone())
        );

        let _ = super::toggle_buffered_path(&f1.to_string_lossy());
        let _ = super::toggle_buffered_path(&f2.to_string_lossy());
        let no_dir = runtime.tokio.block_on(super::search_async("buf".into()));
        assert!(no_dir.items.iter().all(|i| !i.id.ends_with("_to_dir")));

        runtime
            .hub
            .set_active_context(Some(dest_dir.clone()), Vec::new());
        let with_dir = runtime.tokio.block_on(super::search_async("buf".into()));
        assert!(
            with_dir
                .items
                .iter()
                .any(|i| i.id == "file-buffer:copy_to_dir"
                    && i.title == "Copy 2 Files to target_box")
        );
        assert!(
            with_dir
                .items
                .iter()
                .any(|i| i.id == "file-buffer:move_to_dir"
                    && i.title == "Move 2 Files to target_box")
        );

        let copied = runtime
            .tokio
            .block_on(super::activate_async("file-buffer:copy_to_dir".into()));
        assert_eq!(copied.toast, "Copied 2 files");
        assert!(dest_dir.join("alpha.txt").is_file() && dest_dir.join("beta.txt").is_file());

        std::fs::remove_file(dest_dir.join("alpha.txt")).unwrap();
        std::fs::remove_file(dest_dir.join("beta.txt")).unwrap();
        let moved = runtime
            .tokio
            .block_on(super::activate_async("file-buffer:move_to_dir".into()));
        assert_eq!(moved.toast, "Moved 2 files");
        assert!(!f1.exists() && !f2.exists());
        assert!(dest_dir.join("alpha.txt").is_file() && dest_dir.join("beta.txt").is_file());

        super::lock_mutex(&runtime.file_buffer).clear();
        runtime.hub.set_active_context(None, Vec::new());
    }
}
