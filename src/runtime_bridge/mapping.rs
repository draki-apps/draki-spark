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
use super::pasteboard::*;
use super::plugin_actions::*;
use super::preview::*;
use super::runtime::*;
use super::search::*;
use super::summon::*;
use super::triggers::*;
use super::types::*;
use super::{commit_after_debounce, debounce_delay_for_query, supersede_debounce};

pub(in crate::runtime_bridge) fn action_type(action: &ItemAction) -> &'static str {
    match action {
        ItemAction::OpenUrl { .. } => "open_url",
        ItemAction::OpenPath { .. } => "open_path",
        ItemAction::OpenWithApp { .. } => "open_with_app",
        ItemAction::RevealInFinder { .. } => "reveal",
        ItemAction::CopyText { .. } => "copy_text",
        ItemAction::CopyPath { .. } => "copy_path",
        ItemAction::PasteText { .. } => "paste_text",
        ItemAction::CompleteQuery { .. } => "complete_query",
        ItemAction::RunSystemCommand { .. } => "run_system",
        ItemAction::ExecutePlugin { .. } => "execute_plugin",
        ItemAction::RequestOsPermission { .. } => "request_os_permission",
    }
}

/// Toast and launcher behavior for [`ItemAction::RequestOsPermission`].
pub(in crate::runtime_bridge) struct PermissionRequestPlan {
    pub(in crate::runtime_bridge) close_launcher: bool,
    pub(in crate::runtime_bridge) refresh_results: bool,
    pub(in crate::runtime_bridge) toast: String,
}

pub(in crate::runtime_bridge) fn plan_os_permission_request(
    permission_id: &str,
    opened: Result<(), String>,
    zh: bool,
) -> PermissionRequestPlan {
    match opened {
        Ok(()) => PermissionRequestPlan {
            close_launcher: false,
            refresh_results: true,
            toast: permission_opened_toast(permission_id, zh),
        },
        Err(err) => PermissionRequestPlan {
            close_launcher: false,
            refresh_results: false,
            toast: if zh {
                format!("无法打开权限设置：{err}")
            } else {
                format!("Could not open System Settings: {err}")
            },
        },
    }
}

pub(in crate::runtime_bridge) fn permission_opened_toast(permission_id: &str, zh: bool) -> String {
    let (en, zh_label) = match permission_id.trim().to_ascii_lowercase().as_str() {
        "accessibility" => ("Accessibility", "辅助功能"),
        "automation" => ("Automation", "自动化"),
        "full_disk_access" => ("Full Disk Access", "完全磁盘访问权限"),
        "screen_recording" => ("Screen Recording", "屏幕录制"),
        other => {
            return if zh {
                format!("已打开「{other}」权限设置")
            } else {
                format!("Opened System Settings for {other}")
            };
        }
    };
    if zh {
        format!("已打开「{zh_label}」权限设置")
    } else {
        format!("Opened System Settings for {en}")
    }
}
pub(in crate::runtime_bridge) fn copy_toast(
    named_id: Option<&str>,
    text: &str,
    path_style: bool,
) -> String {
    match named_id {
        Some("copy-path") => format!("Copied path: {text}"),
        Some("copy-absolute-path") => format!("Copied absolute path: {text}"),
        Some("copy-name") => format!("Copied filename: {text}"),
        _ if path_style => format!("Copied path: {text}"),
        _ => "Copied".to_string(),
    }
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::runtime_bridge) struct OpenWithArgv {
    pub(in crate::runtime_bridge) program: String,
    pub(in crate::runtime_bridge) args: Vec<String>,
}
pub(in crate::runtime_bridge) fn open_with_app_argv(app: &str, path: &str) -> OpenWithArgv {
    let app = app.trim();
    let path = path.trim();
    #[cfg(target_os = "macos")]
    {
        let bundle = std::path::Path::new(app)
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("app"));
        if !app.contains('/') || bundle {
            return OpenWithArgv {
                program: "/usr/bin/open".to_string(),
                args: vec![
                    "-a".to_string(),
                    app.to_string(),
                    "--".to_string(),
                    path.to_string(),
                ],
            };
        }
    }
    OpenWithArgv {
        program: app.to_string(),
        args: vec![path.to_string()],
    }
}
pub(in crate::runtime_bridge) fn open_with_app(app: &str, path: &str) -> anyhow::Result<()> {
    let argv = open_with_app_argv(app, path);
    if argv.program.is_empty() || argv.args.iter().any(|arg| arg.is_empty()) {
        anyhow::bail!("missing app or path");
    }
    let status = std::process::Command::new(&argv.program)
        .args(&argv.args)
        .status()
        .with_context(|| format!("launch {}", argv.program))?;
    if status.success() {
        Ok(())
    } else {
        anyhow::bail!("open exited with {status}");
    }
}
pub(in crate::runtime_bridge) fn restarts_dock_or_finder(
    plugin_id: &str,
    action_id: &str,
    payload: &str,
) -> bool {
    plugin_id == "os-system"
        && (payload.starts_with("dock")
            || payload.starts_with("finder")
            || action_id.starts_with("direct:dock")
            || action_id.starts_with("direct:finder"))
}
pub(in crate::runtime_bridge) fn refocus_launcher() {
    if let Some(handle) = APP_HANDLE.get() {
        let _ = handle.window(WindowCommand::Focus);
    }
}
pub(in crate::runtime_bridge) fn secondary_tooltip(
    label: &str,
    slot: usize,
    shortcut: &str,
) -> String {
    let alt = format!("⌥{}", slot + 1);
    let shortcut = shortcut.trim();
    if shortcut.is_empty() {
        format!("{label} · {alt}")
    } else {
        format!("{label} · {alt} · {shortcut}")
    }
}
pub(in crate::runtime_bridge) fn map_secondary_actions(
    actions: &[spark_core::NamedAction],
) -> Vec<SecondaryActionSnapshot> {
    actions
        .iter()
        .take(5)
        .enumerate()
        .map(|(slot, action)| {
            let icon_key = action.icon_key.clone().unwrap_or_default();
            let icon_path = if icon_key.is_empty() {
                String::new()
            } else {
                crate::app_icons::resolve_action_icon_path(&icon_key)
            };
            SecondaryActionSnapshot {
                id: action.id.clone(),
                label: action.label.clone(),
                shortcut_hint: action.shortcut_hint.clone(),
                icon_path,
                tooltip: secondary_tooltip(&action.label, slot, &action.shortcut_hint),
                icon_key,
            }
        })
        .collect()
}
pub(in crate::runtime_bridge) fn map_control(
    control: Option<ItemControl>,
) -> (String, bool, String, Vec<ControlChoiceSnapshot>) {
    match control {
        Some(ItemControl::Toggle { checked, .. }) => {
            ("toggle".to_string(), checked, String::new(), Vec::new())
        }
        Some(ItemControl::Choices { selected, options }) => {
            let mapped = options
                .into_iter()
                .map(|choice| ControlChoiceSnapshot {
                    value: choice.value,
                    label: choice.label,
                })
                .collect();
            ("choices".to_string(), false, selected, mapped)
        }
        None => (String::new(), false, String::new(), Vec::new()),
    }
}
pub(in crate::runtime_bridge) fn action_is_reveal(action: &ItemAction) -> bool {
    matches!(action, ItemAction::RevealInFinder { .. })
}
pub(in crate::runtime_bridge) fn action_is_copy_path(action: &ItemAction) -> bool {
    matches!(action, ItemAction::CopyPath { .. })
}
pub(in crate::runtime_bridge) fn map_item(item: SearchItem) -> SnapshotItem {
    let kind = item.kind.as_str().to_string();
    let icon_key = if item.icon_key.is_empty() {
        kind.clone()
    } else {
        item.icon_key
    };
    let path = item.path.unwrap_or_default();
    let is_app_bundle = path
        .as_bytes()
        .get(path.len().wrapping_sub(4)..)
        .is_some_and(|ext| ext.eq_ignore_ascii_case(b".app"));
    let icon_path = if kind == "app" || is_app_bundle {
        crate::app_icons::cached_app_icon(&path)
    } else {
        String::new()
    };
    let can_reveal = action_is_reveal(&item.primary_action)
        || item
            .secondary_actions
            .iter()
            .any(|action| action_is_reveal(&action.action));
    let can_copy_path = action_is_copy_path(&item.primary_action)
        || item
            .secondary_actions
            .iter()
            .any(|action| action_is_copy_path(&action.action));
    let (control_kind, control_checked, control_value, control_options) = map_control(item.control);
    SnapshotItem {
        id: item.id,
        title: item.title,
        subtitle: item.subtitle,
        kind,
        icon_key,
        icon_path,
        badge: item.badge.unwrap_or_default(),
        path,
        preview_text: item.preview_text.unwrap_or_default(),
        autocomplete: item.autocomplete.unwrap_or_default(),
        primary_action: action_type(&item.primary_action).to_string(),
        can_reveal,
        can_copy_path,
        secondary_actions: map_secondary_actions(&item.secondary_actions),
        control_kind,
        control_checked,
        control_value,
        control_options,
    }
}
pub(in crate::runtime_bridge) fn map_browser_source(
    card: spark_cap_browser::BrowserSourceCard,
) -> BrowserSourceCard {
    BrowserSourceCard {
        id: card.id,
        name: card.name,
        enabled: card.enabled,
    }
}
pub(in crate::runtime_bridge) fn map_snippet(entry: spark_core::SnippetEntry) -> SnippetCard {
    SnippetCard {
        id: entry.id,
        name: entry.name,
        keywords: entry.keywords,
        body: entry.body,
    }
}
pub(in crate::runtime_bridge) fn map_hotkey_card(
    binding: &PluginHotkeyBinding,
) -> PluginHotkeyCard {
    PluginHotkeyCard {
        plugin_id: binding.plugin_id.clone(),
        label: binding.label.clone(),
        trigger: binding.trigger.clone(),
        shortcut: binding.shortcut.clone(),
        enabled: binding.enabled,
    }
}
pub(in crate::runtime_bridge) fn github_plugin_id(host: &WasmPluginHost) -> String {
    host.loaded_manifests()
        .into_iter()
        .find(|manifest| {
            manifest.trigger.eq_ignore_ascii_case("gh")
                || manifest.id.to_ascii_lowercase().contains("github")
                || manifest.name.to_ascii_lowercase().contains("github")
        })
        .map(|manifest| manifest.id)
        .unwrap_or_else(|| "github".to_string())
}
