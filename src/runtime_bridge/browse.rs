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
use super::triggers::*;
use super::types::*;
use super::{commit_after_debounce, debounce_delay_for_query, supersede_debounce};

fn effective_home_dir() -> Option<PathBuf> {
    spark_core::bdd_fixture::active()
        .and_then(|fixture| fixture.home_dir())
        .or_else(dirs::home_dir)
}

pub(in crate::runtime_bridge) fn expand_browse_path(raw: &str) -> PathBuf {
    if raw == "~" || raw == "~/" || raw == "~\\" {
        return effective_home_dir().unwrap_or_else(|| PathBuf::from("~"));
    }
    if let Some(rest) = raw.strip_prefix("~/").or_else(|| raw.strip_prefix("~\\"))
        && let Some(home) = effective_home_dir()
    {
        return home.join(rest);
    }
    PathBuf::from(raw)
}
/// Directory a `/`, `~`, or drive-letter browse is listing, when that directory exists on disk.
pub(in crate::runtime_bridge) fn resolved_grep_directory(query: &str) -> Option<PathBuf> {
    let trimmed = query.trim();
    if trimmed.is_empty() || !spark_core::files::is_path_browse_query(trimmed) {
        return None;
    }
    let expanded = expand_browse_path(trimmed);
    if trimmed == "~"
        || trimmed == "~/"
        || trimmed == "/"
        || trimmed.ends_with('/')
        || trimmed.ends_with('\\')
        || expanded.is_dir()
    {
        return expanded.is_dir().then_some(expanded);
    }
    let parent = expanded.parent()?;
    parent.is_dir().then(|| parent.to_path_buf())
}
pub(in crate::runtime_bridge) fn sync_active_browse_context(hub: &PluginHub, query: &str) {
    let Some(dir) = resolved_grep_directory(query) else {
        return;
    };
    hub.set_active_context(Some(dir.clone()), selected_files_for_browse(query, &dir));
}
pub(in crate::runtime_bridge) fn selected_files_for_browse(
    query: &str,
    dir: &Path,
) -> Vec<PathBuf> {
    let trimmed = query.trim();
    if trimmed == "~"
        || trimmed == "~/"
        || trimmed == "/"
        || trimmed.ends_with('/')
        || trimmed.ends_with('\\')
    {
        return Vec::new();
    }
    let expanded = expand_browse_path(trimmed);
    if expanded.is_file() && expanded.parent().is_some_and(|parent| parent == dir) {
        vec![expanded]
    } else {
        Vec::new()
    }
}
pub(in crate::runtime_bridge) fn directory_browse_query(path: &Path) -> String {
    let raw = spark_core::files::shorten_home_path(&path.to_string_lossy());
    let shortened = if spark_core::files::is_windows_drive_path(&raw) {
        raw.replace('\\', "/")
    } else {
        raw
    };
    if shortened == "/" {
        return "/".to_string();
    }
    if shortened == "~" {
        return "~/".to_string();
    }
    if shortened.ends_with('/') {
        shortened
    } else {
        format!("{shortened}/")
    }
}
#[cfg(test)]
pub(in crate::runtime_bridge) fn test_runtime_root() -> &'static PathBuf {
    static ROOT: OnceLock<PathBuf> = OnceLock::new();
    ROOT.get_or_init(|| {
        static SEQ: AtomicU64 = AtomicU64::new(0);
        let seq = SEQ.fetch_add(1, Ordering::Relaxed);
        let root =
            std::env::temp_dir().join(format!("spark-test-runtime-{}-{seq}", std::process::id()));
        let _ = std::fs::create_dir_all(root.join("config"));
        let _ = std::fs::create_dir_all(root.join("data"));
        root
    })
}
#[cfg(test)]
pub(in crate::runtime_bridge) fn isolate_test_runtime_dirs() {
    let _ = test_runtime_root();
}
#[cfg(test)]
pub(crate) fn launcher_test_guard() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: Mutex<()> = Mutex::new(());
    LOCK.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}
#[cfg(test)]
pub(crate) fn stage_plain_summon_for_test() {
    let runtime = install();
    replace_pending(&runtime, PendingSummon::Empty);
}
#[cfg(test)]
pub(crate) fn stage_explicit_summon_for_test(trigger: &str) {
    let runtime = install();
    replace_pending(&runtime, PendingSummon::Trigger(trigger.to_string()));
}
