#![allow(unused_imports)]
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use anyhow::Context;
use draki_plugin_clipboard::{ClipboardPlugin, DummyClipboardListener, SystemClipboard};
use draki_plugin_opener::OpenerPlugin;
use draki_runtime::{AppHandle, WindowCommand};
use spark_core::file_buffer::{self, BufferToggle, FileBuffer};
use spark_core::system::execute_system_command;
use spark_core::{
    ActiveContext, AsyncPluginProvider, ClipboardStore, ContextProviderRegistry, FilePreview,
    FrontmostAppRef, HotkeySetupManager, ItemAction, ItemControl, ItemKind, PluginActionOutcome,
    PluginHotkeyBinding, PluginHotkeyStore, QueryResponse, SearchItem, SparkEngine,
    SpotlightConflictStatus, SummonContext, TaskScope, TriggerBadge, detect_summon_context,
    preview_path_page_async,
};
use spark_plugin_host::WasmPluginHost;
use tokio_util::sync::CancellationToken;

use crate::plugin_hub::PluginHub;

use super::activate::*;
use super::browse::*;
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
use super::triggers::*;
use super::types::*;
use super::{commit_after_debounce, debounce_delay_for_query, supersede_debounce};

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
pub(in crate::runtime_bridge) fn buffer_result_items(
    buffer: &FileBuffer,
    filter: &str,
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
    let mut items = buffer.batch_items(None, vscode);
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
    ]
    .iter()
    .any(|path| Path::new(path).is_dir())
}
pub(in crate::runtime_bridge) fn dispatch_buffer_action(
    buffer: &Mutex<FileBuffer>,
    action_id: &str,
    payload: &str,
) -> anyhow::Result<file_buffer::BatchOutcome> {
    let action = file_buffer::parse_batch_action(action_id, payload)?;
    let guard = lock_mutex(buffer);
    guard.prune_missing();
    let paths = guard.paths();
    let outcome = file_buffer::execute_batch_action(&paths, action)?;
    if outcome.should_clear_buffer {
        guard.clear();
    }
    Ok(outcome)
}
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
/// macOS reads images only when the pasteboard change count moves. Linux and Windows have no
/// change count, so the watcher polls on a calm cadence and `ClipboardStore::record_image`
/// drops duplicate PNG bytes by SHA-256.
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
    #[cfg(not(target_os = "macos"))]
    {
        None
    }
}
