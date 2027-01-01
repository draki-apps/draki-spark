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
use super::types::*;
use super::{commit_after_debounce, debounce_delay_for_query, supersede_debounce};

pub(in crate::runtime_bridge) fn lock_mutex<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().expect("spark mutex poisoned")
}
pub(in crate::runtime_bridge) fn view_from_status(status: SpotlightConflictStatus) -> HotkeyView {
    let wants_cmd_space = status.active_hotkey.eq_ignore_ascii_case("Cmd+Space");
    HotkeyView {
        spotlight_conflict: status.input_source_conflict
            || (wants_cmd_space && status.macos_spotlight_enabled),
        spotlight_disabled_by_spark: status.spotlight_disabled_by_spark,
        hotkey_guidance: status.guidance,
        show_onboarding: cfg!(target_os = "macos") && status.needs_onboarding,
        active_hotkey: status.active_hotkey,
    }
}
pub(in crate::runtime_bridge) fn presented_trigger(
    query: &str,
    badge: Option<TriggerBadge>,
) -> (String, String, String, String) {
    let fields = trigger_fields(badge);
    if fields.0 != "none" {
        return fields;
    }
    bare_keyword_trigger(query).unwrap_or(fields)
}
pub(in crate::runtime_bridge) fn bare_keyword_trigger(
    query: &str,
) -> Option<(String, String, String, String)> {
    let keyword = query.split_whitespace().next()?;
    let kind = ui_kind_for_keyword(&keyword.to_ascii_lowercase())?;
    let label = ui_trigger_label(&kind, String::new());
    let placeholder = keyword_placeholder(&kind);
    Some((kind, label, keyword.to_string(), placeholder))
}
pub(in crate::runtime_bridge) fn ui_kind_for_keyword(keyword: &str) -> Option<String> {
    let kind = match keyword {
        "b64" | "hash" => "hash",
        "zip" => "archive",
        "top" => "top",
        "port" => "port",
        "tab" => "tabs",
        "qr" => "qr",
        "dk" => "docker",
        "k8s" => "k8s",
        "ssh" => "ssh",
        "crate" => "crates",
        "npm" => "npm",
        "clip" => "clip",
        "otp" => "otp",
        "jwt" => "jwt",
        "img" => "image",
        "pdf" => "pdf",
        "ocr" => "ocr",
        _ => return None,
    };
    Some(kind.to_string())
}
pub(in crate::runtime_bridge) fn keyword_placeholder(kind: &str) -> String {
    match kind {
        "hash" => "Text, file path, checksum, or Base64",
        "archive" => "Compress the selection, or extract a .zip",
        "top" => "Filter processes, or type cpu / mem",
        "port" => "Filter by port number (e.g. 3000) or process name",
        "tabs" => "Search open browser tabs by title or URL",
        "qr" => "Enter URL or text (empty uses active browser tab URL)",
        "docker" => "Containers, or `img <name>` to search & run images",
        "k8s" => "Pods, `ctx` contexts, `ns` namespaces, or `pf` port-forward",
        "ssh" => "Search SSH hosts by alias, IP, or user",
        "crates" => "Search crates.io (or empty to check Cargo.toml updates)",
        "npm" => "Search npm packages (or empty to check package.json updates)",
        "clip" => "Clean URL or clip active tab as Markdown",
        "otp" => "Search 2FA codes, otp add <uri>, pw 24, or key ed25519",
        "jwt" => "Paste a JWT (eyJ...) or select a .pem/.crt/.cer file",
        "image" => "Scan document, convert PNG/JPG/WebP, strip EXIF, or merge to PDF",
        "pdf" => "Merge selected PDFs, extract text/OCR, or export pages as PNG",
        "ocr" => "Capture screen OCR, scan QR code from screen/clipboard/image",
        _ => return default_placeholder(),
    }
    .to_string()
}
pub(in crate::runtime_bridge) fn trigger_fields(
    badge: Option<TriggerBadge>,
) -> (String, String, String, String) {
    match badge {
        Some(badge) => {
            let kind = resolve_ui_trigger_kind(&badge);
            let label = ui_trigger_label(&kind, badge.label);
            let placeholder = if badge.placeholder.is_empty() {
                default_placeholder()
            } else {
                badge.placeholder
            };
            (kind, label, badge.keyword, placeholder)
        }
        None => (
            "none".to_string(),
            String::new(),
            String::new(),
            default_placeholder(),
        ),
    }
}
pub(in crate::runtime_bridge) fn resolve_ui_trigger_kind(badge: &TriggerBadge) -> String {
    let kw = badge.keyword.to_ascii_lowercase();
    match kw.as_str() {
        "gpt" | "ai" | "claude" | "grok" | "gemini" | "pplx" => "ai".to_string(),
        "em" => "emoji".to_string(),
        "dev" => "devtools".to_string(),
        "tr" => "translate".to_string(),
        "bm" => "bookmarks".to_string(),
        "bw" => "bitwarden".to_string(),
        "ts" => "tailscale".to_string(),
        "kill" => "kill".to_string(),
        "snip" => "snippets".to_string(),
        "bh" => "history".to_string(),
        "code" => "code".to_string(),
        "sys" => "system".to_string(),
        "case" => "case".to_string(),
        "color" => "color".to_string(),
        "rg" => "rg".to_string(),
        "gh" => "github".to_string(),
        "ql" => "quicklink".to_string(),
        "win" => "windows".to_string(),
        "menu" => "menu".to_string(),
        "wm" => "window".to_string(),
        "buf" => "buffer".to_string(),
        "hash" | "b64" => "hash".to_string(),
        "zip" => "archive".to_string(),
        "top" => "top".to_string(),
        "port" => "port".to_string(),
        "tab" => "tabs".to_string(),
        "qr" => "qr".to_string(),
        "dk" => "docker".to_string(),
        "k8s" => "k8s".to_string(),
        "ssh" => "ssh".to_string(),
        "crate" => "crates".to_string(),
        "npm" => "npm".to_string(),
        "clip" => "clip".to_string(),
        "otp" => "otp".to_string(),
        "jwt" => "jwt".to_string(),
        "img" => "image".to_string(),
        "pdf" => "pdf".to_string(),
        "ocr" => "ocr".to_string(),
        _ => badge.kind.as_str().to_string(),
    }
}
pub(in crate::runtime_bridge) fn ui_trigger_label(kind: &str, fallback: String) -> String {
    match kind {
        "quicklink" => "Quicklink".to_string(),
        "windows" => "Windows".to_string(),
        "menu" => "Menu Bar".to_string(),
        "window" => "Window".to_string(),
        "buffer" => "Buffer".to_string(),
        "hash" => "Hash".to_string(),
        "archive" => "Archive".to_string(),
        "top" => "Processes".to_string(),
        "port" => "Ports".to_string(),
        "tabs" => "Tabs".to_string(),
        "qr" => "QR Code".to_string(),
        "docker" => "Docker".to_string(),
        "k8s" => "Kubernetes".to_string(),
        "ssh" => "SSH".to_string(),
        "crates" => "Crates".to_string(),
        "npm" => "npm".to_string(),
        "clip" => "Clipper".to_string(),
        "otp" => "2FA / Secrets".to_string(),
        "jwt" => "JWT / Cert".to_string(),
        "image" => "Image & Scan".to_string(),
        "pdf" => "PDF".to_string(),
        "ocr" => "OCR & QR".to_string(),
        _ => fallback,
    }
}
pub(in crate::runtime_bridge) fn default_placeholder() -> String {
    "Search apps, files, math, or gg · ddg · gpt · gh · cb · /".to_string()
}
