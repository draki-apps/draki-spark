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
use super::buffer::*;
use super::catalog::*;
use super::clipboard::*;
use super::launcher::*;
use super::mapping::*;
use super::pasteboard::*;
use super::plugin_actions::*;
use super::runtime::*;
use super::search::*;
use super::summon::*;
use super::triggers::*;
use super::types::*;
use super::{commit_after_debounce, debounce_delay_for_query, supersede_debounce};

pub fn stale_preview() -> PreviewFuture {
    Box::pin(async { PreviewSnapshot::stale() })
}
/// Asynchronously loads a bounded directory listing or syntax-highlighted file preview,
/// cancelling any superseded preview request immediately so arrow-key scrolling stays smooth.
pub fn load_preview_async(path: String) -> PreviewFuture {
    load_preview_page_async(path, 1)
}
/// Loads one page of a rich preview, sharing the preview generation token with
/// [`load_preview_async`] so a newer selection cancels the in-flight page.
pub fn preview_file_page_async(path: String, page: u32) -> PreviewFuture {
    load_preview_page_async(path, page.max(1))
}
pub(in crate::runtime_bridge) fn load_preview_page_async(path: String, page: u32) -> PreviewFuture {
    let trimmed = path.trim().to_string();
    if trimmed.is_empty() {
        return stale_preview();
    }
    let runtime = install();
    let hub = Arc::clone(&runtime.hub);
    let generation = PREVIEW_GEN.fetch_add(1, Ordering::AcqRel) + 1;
    let cancel = runtime.scope.token().child_token();
    {
        let mut active = lock_mutex(&runtime.preview_cancel);
        if let Some(prev) = active.replace(cancel.clone()) {
            prev.cancel();
        }
    }
    Box::pin(async move {
        let joined = runtime.tokio.spawn(async move {
            let registry = hub.preview_registry();
            let path = PathBuf::from(trimmed);
            let preview = tokio::select! {
                biased;
                _ = cancel.cancelled() => None,
                preview = spark_preview::preview_path_page_with_registry_async(registry.as_ref(), path, page, cancel.clone()) => preview,
            };
            if cancel.is_cancelled() || PREVIEW_GEN.load(Ordering::Acquire) != generation {
                return PreviewSnapshot::stale();
            }
            preview.map_or_else(PreviewSnapshot::stale, PreviewSnapshot::from_core)
        });
        joined.await.unwrap_or_else(|_| PreviewSnapshot::stale())
    })
}
/// Asks the primary window to open macOS Quick Look for an existing file.
///
/// Non-files and empty paths are ignored. The host no-ops the panel off macOS.
pub fn quick_look_file(path: &str) -> bool {
    let trimmed = path.trim();
    if trimmed.is_empty() {
        return false;
    }
    let path_buf = Path::new(trimmed);
    if !path_buf.is_file() {
        return false;
    }
    let absolute = path_buf
        .canonicalize()
        .unwrap_or_else(|_| path_buf.to_path_buf());
    let text = absolute.to_string_lossy().into_owned();
    #[cfg(test)]
    lock_mutex(&QUICK_LOOK_LOG).push(text.clone());
    if let Some(handle) = APP_HANDLE.get() {
        crate::window_focus::note_quick_look_opened();
        let _ = handle.preview_file(draki_runtime::PRIMARY_WINDOW_LABEL, text);
    }
    true
}
#[cfg(test)]
pub(in crate::runtime_bridge) static QUICK_LOOK_LOG: Mutex<Vec<String>> = Mutex::new(Vec::new());
#[cfg(test)]
pub(crate) fn take_quick_look_log() -> Vec<String> {
    std::mem::take(&mut *lock_mutex(&QUICK_LOOK_LOG))
}
pub fn reveal_path(path: &str) -> anyhow::Result<()> {
    install().reveal_path_inner(path)
}
pub fn copy_text(text: &str) -> anyhow::Result<()> {
    install().copy_text_inner(text)
}
/// Fields needed to yank a result without consulting the open preview pane.
pub struct YankSource<'a> {
    pub kind: &'a str,
    pub title: &'a str,
    pub subtitle: &'a str,
    pub path: &'a str,
    pub preview_text: &'a str,
    pub badge: &'a str,
    pub icon_key: &'a str,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct YankedValue {
    pub text: String,
    pub toast: String,
}
pub(in crate::runtime_bridge) fn yank_nonempty(value: &str) -> Option<&str> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed)
    }
}
/// Smart yank of the selected item's primary value.
///
/// File, folder, and app rows yield a path. Web rows yield a URL. Calculator rows
/// yield the result. Clipboard and snippet rows yield text. Anything else falls
/// back through preview text, path, subtitle, then title. The open preview path
/// is intentionally not an input.
pub fn yank_selected_value(item: &YankSource<'_>) -> Option<YankedValue> {
    let kind = item.kind;
    let snippet = item.badge.eq_ignore_ascii_case("snippet")
        || item.icon_key.eq_ignore_ascii_case("snippet")
        || kind.eq_ignore_ascii_case("snippet");
    let (text, toast) = if matches!(kind, "file" | "folder" | "directory" | "app") {
        (
            yank_nonempty(item.path)
                .or_else(|| yank_nonempty(item.preview_text))
                .or_else(|| yank_nonempty(item.subtitle))
                .or_else(|| yank_nonempty(item.title))?,
            "Copied path",
        )
    } else if kind == "web" {
        (
            yank_nonempty(item.subtitle)
                .or_else(|| yank_nonempty(item.path))
                .or_else(|| yank_nonempty(item.preview_text))
                .or_else(|| yank_nonempty(item.title))?,
            "Copied URL",
        )
    } else if kind == "calc" {
        (
            yank_nonempty(item.title)
                .or_else(|| yank_nonempty(item.preview_text))
                .or_else(|| yank_nonempty(item.subtitle))?,
            "Copied result",
        )
    } else if kind == "clipboard" || snippet {
        (
            yank_nonempty(item.preview_text)
                .or_else(|| yank_nonempty(item.subtitle))
                .or_else(|| yank_nonempty(item.title))?,
            "Copied text",
        )
    } else {
        let text = yank_nonempty(item.preview_text)
            .or_else(|| yank_nonempty(item.path))
            .or_else(|| yank_nonempty(item.subtitle))
            .or_else(|| yank_nonempty(item.title))?;
        let toast = if yank_nonempty(item.path).is_some_and(|path| path == text) {
            "Copied path"
        } else if text.contains("://") {
            "Copied URL"
        } else {
            "Copied text"
        };
        (text, toast)
    };
    Some(YankedValue {
        text: text.to_string(),
        toast: toast.to_string(),
    })
}
