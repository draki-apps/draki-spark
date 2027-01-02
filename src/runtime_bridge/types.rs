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
use super::preview::*;
use super::runtime::*;
use super::search::*;
use super::summon::*;
use super::triggers::*;
use super::{commit_after_debounce, debounce_delay_for_query, supersede_debounce};

pub(in crate::runtime_bridge) const SEARCH_LIMIT: usize = 16;
pub(in crate::runtime_bridge) const CLIPBOARD_POLL_FAST: Duration = Duration::from_millis(400);
pub(in crate::runtime_bridge) const CLIPBOARD_POLL_IDLE: Duration = Duration::from_millis(1200);
pub(in crate::runtime_bridge) const CLIPBOARD_IMAGE_FALLBACK: Duration = Duration::from_secs(2);
pub(in crate::runtime_bridge) const BROWSER_TAB_PROBE_TIMEOUT: Duration =
    Duration::from_millis(350);
pub(in crate::runtime_bridge) type OsClipboard =
    ClipboardPlugin<SystemClipboard, DummyClipboardListener>;
pub(in crate::runtime_bridge) type BoxedFuture<T> =
    Pin<Box<dyn std::future::Future<Output = T> + Send>>;
pub type SearchFuture = BoxedFuture<SearchSnapshot>;
pub type BootstrapFuture = BoxedFuture<BootstrapSnapshot>;
pub type ActionFuture = BoxedFuture<ActionFeedback>;
pub type PreviewFuture = BoxedFuture<FilePreviewSnapshot>;
pub type LeapFuture = BoxedFuture<LeapOutcome>;
/// Result of a Normal-mode Leap action. One future type so preview, search, and
/// activation can share a single shortcut binding.
#[derive(Debug, Clone)]
pub enum LeapOutcome {
    Idle,
    Search(SearchSnapshot),
    Preview(PreviewSnapshot),
    Action(ActionFeedback),
}
pub fn leap_idle() -> LeapFuture {
    Box::pin(async { LeapOutcome::Idle })
}
pub fn leap_preview(future: PreviewFuture) -> LeapFuture {
    Box::pin(async move { LeapOutcome::Preview(future.await) })
}
pub fn leap_action(future: ActionFuture) -> LeapFuture {
    Box::pin(async move { LeapOutcome::Action(future.await) })
}
#[derive(Debug, Clone)]
pub struct PreviewDirEntrySnapshot {
    pub name: String,
    pub path: String,
    pub is_dir: bool,
    pub meta: String,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreviewGrepSpanSnapshot {
    pub text: String,
    pub is_match: bool,
}
#[derive(Debug, Clone)]
pub struct PreviewGrepLineSnapshot {
    pub line_no: String,
    pub before: String,
    pub matched: String,
    pub after: String,
    pub segments: Vec<PreviewGrepSpanSnapshot>,
    pub is_match: bool,
}
#[derive(Debug, Clone)]
pub struct PreviewSnapshot {
    pub stale: bool,
    pub path: String,
    pub name: String,
    pub kind: String,
    pub language: String,
    pub summary: String,
    pub markdown: String,
    pub entries: Vec<PreviewDirEntrySnapshot>,
    pub grep_lines: Vec<PreviewGrepLineSnapshot>,
    pub truncated: bool,
    pub image_path: String,
    pub width: u32,
    pub height: u32,
    pub page: u32,
    pub page_count: u32,
    pub duration_ms: u64,
}
/// Alias used by the launcher when propagating rich file previews.
pub type FilePreviewSnapshot = PreviewSnapshot;
impl PreviewSnapshot {
    pub fn stale() -> Self {
        Self {
            stale: true,
            path: String::new(),
            name: String::new(),
            kind: String::new(),
            language: String::new(),
            summary: String::new(),
            markdown: String::new(),
            entries: Vec::new(),
            grep_lines: Vec::new(),
            truncated: false,
            image_path: String::new(),
            width: 0,
            height: 0,
            page: 0,
            page_count: 0,
            duration_ms: 0,
        }
    }

    pub(in crate::runtime_bridge) fn from_core(preview: FilePreview) -> Self {
        Self {
            stale: false,
            path: preview.path,
            name: preview.name,
            kind: preview.kind,
            language: preview.language,
            summary: preview.summary,
            markdown: preview.markdown,
            entries: preview
                .entries
                .into_iter()
                .map(|entry| PreviewDirEntrySnapshot {
                    name: entry.name,
                    path: entry.path,
                    is_dir: entry.is_dir,
                    meta: entry.meta,
                })
                .collect(),
            grep_lines: Vec::new(),
            truncated: preview.truncated,
            image_path: preview.image_path,
            width: preview.width,
            height: preview.height,
            page: preview.page,
            page_count: preview.page_count,
            duration_ms: preview.duration_ms,
        }
    }
}
#[derive(Debug, Clone)]
pub struct SnapshotItem {
    pub id: String,
    pub title: String,
    pub subtitle: String,
    pub kind: String,
    pub icon_key: String,
    pub icon_path: String,
    pub badge: String,
    pub path: String,
    pub preview_text: String,
    pub autocomplete: String,
    pub primary_action: String,
    pub can_reveal: bool,
    pub can_copy_path: bool,
    pub secondary_actions: Vec<SecondaryActionSnapshot>,
    pub control_kind: String,
    pub control_checked: bool,
    pub control_value: String,
    pub control_options: Vec<ControlChoiceSnapshot>,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SecondaryActionSnapshot {
    pub id: String,
    pub label: String,
    pub shortcut_hint: String,
    pub icon_key: String,
    pub icon_path: String,
    pub tooltip: String,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ControlChoiceSnapshot {
    pub value: String,
    pub label: String,
}
#[derive(Debug, Clone)]
pub struct PluginHotkeyCard {
    pub plugin_id: String,
    pub label: String,
    pub trigger: String,
    pub shortcut: String,
    pub enabled: bool,
}
#[derive(Debug, Clone)]
pub struct SearchSnapshot {
    pub stale: bool,
    pub generation: u64,
    pub query: String,
    pub trigger_kind: String,
    pub trigger_label: String,
    pub trigger_keyword: String,
    pub trigger_placeholder: String,
    pub trigger_icon_key: String,
    pub trigger_tone: String,
    pub items: Vec<SnapshotItem>,
    pub status_hint: String,
    /// Finder child to highlight after a directory browse. Empty summons leave this unset.
    pub select_path: Option<String>,
    pub buffer_count: usize,
}
impl SearchSnapshot {
    pub fn stale() -> Self {
        Self {
            stale: true,
            generation: 0,
            query: String::new(),
            trigger_kind: "none".to_string(),
            trigger_label: String::new(),
            trigger_keyword: String::new(),
            trigger_placeholder: String::new(),
            trigger_icon_key: String::new(),
            trigger_tone: String::new(),
            items: Vec::new(),
            status_hint: String::new(),
            select_path: None,
            buffer_count: 0,
        }
    }
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BrowserSourceCard {
    pub id: String,
    pub name: String,
    pub enabled: bool,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SnippetCard {
    pub id: String,
    pub name: String,
    pub keywords: Vec<String>,
    pub body: String,
}
#[derive(Debug, Clone)]
pub struct BootstrapSnapshot {
    pub active_hotkey: String,
    pub spotlight_conflict: bool,
    pub spotlight_disabled_by_spark: bool,
    pub hotkey_guidance: String,
    pub show_onboarding: bool,
    pub search: SearchSnapshot,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SnippetFillField {
    pub index: u32,
    pub label: String,
    pub value: String,
}
#[derive(Debug, Clone)]
pub struct ActionFeedback {
    pub toast: String,
    pub refresh: bool,
    pub search: SearchSnapshot,
    pub snippet_fill_id: String,
    pub snippet_fill_name: String,
    pub snippet_fill_body: String,
    pub snippet_fill_clipboard: String,
    pub snippet_fill_fields: Vec<SnippetFillField>,
}
impl ActionFeedback {
    pub fn toast(message: impl Into<String>) -> Self {
        Self {
            toast: message.into(),
            refresh: false,
            search: SearchSnapshot::stale(),
            snippet_fill_id: String::new(),
            snippet_fill_name: String::new(),
            snippet_fill_body: String::new(),
            snippet_fill_clipboard: String::new(),
            snippet_fill_fields: Vec::new(),
        }
    }

    pub(in crate::runtime_bridge) fn refreshed(
        toast: impl Into<String>,
        search: SearchSnapshot,
    ) -> Self {
        Self {
            toast: toast.into(),
            refresh: true,
            search,
            ..Self::toast(String::new())
        }
    }
}
#[derive(Debug, Clone)]
pub struct HotkeyView {
    pub active_hotkey: String,
    pub spotlight_conflict: bool,
    pub spotlight_disabled_by_spark: bool,
    pub hotkey_guidance: String,
    pub show_onboarding: bool,
}

/// Maps `#RRGGBB` onto the eight launcher tones. Washed-out colors become neutral.
pub fn tone_for_accent_hex(hex: &str) -> &'static str {
    let Some((hue, saturation, lightness)) = hsl_from_hex(hex) else {
        return "neutral";
    };
    if saturation < 0.16 || !(0.12..=0.94).contains(&lightness) {
        return "neutral";
    }
    match hue {
        value if value < 15.0 || value >= 345.0 => "red",
        value if value < 70.0 => "orange",
        value if value < 168.0 => "green",
        value if value < 200.0 => "cyan",
        value if value < 250.0 => "blue",
        value if value < 320.0 => "purple",
        value if value < 345.0 => "pink",
        _ => "neutral",
    }
}

fn hsl_from_hex(hex: &str) -> Option<(f32, f32, f32)> {
    let hex = hex.trim().trim_start_matches('#');
    if hex.len() != 6 {
        return None;
    }
    let value = u32::from_str_radix(hex, 16).ok()?;
    let channels = [
        ((value >> 16) & 0xff) as f32 / 255.0,
        ((value >> 8) & 0xff) as f32 / 255.0,
        (value & 0xff) as f32 / 255.0,
    ];
    let max = channels[0].max(channels[1]).max(channels[2]);
    let min = channels[0].min(channels[1]).min(channels[2]);
    let lightness = (max + min) / 2.0;
    let delta = max - min;
    if delta < f32::EPSILON {
        return Some((0.0, 0.0, lightness));
    }
    let saturation = delta / (1.0 - (2.0 * lightness - 1.0).abs());
    let sector = if (max - channels[0]).abs() <= f32::EPSILON {
        (channels[1] - channels[2]) / delta
    } else if (max - channels[1]).abs() <= f32::EPSILON {
        (channels[2] - channels[0]) / delta + 2.0
    } else {
        (channels[0] - channels[1]) / delta + 4.0
    };
    let wrapped = (sector % 6.0 + 6.0) % 6.0;
    Some((wrapped * 60.0, saturation, lightness))
}
