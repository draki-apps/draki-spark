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

use super::browse::*;
use super::buffer::*;
use super::catalog::*;
use super::clipboard::*;
use super::launcher::*;
use super::mapping::*;
use super::marks::*;
use super::pasteboard::*;
use super::plugin_actions::*;
use super::preview::*;
use super::runtime::*;
use super::search::*;
use super::summon::*;
use super::triggers::*;
use super::types::*;
use super::{commit_after_debounce, debounce_delay_for_query, supersede_debounce};

pub fn activate_async(id: String) -> ActionFuture {
    let runtime = install();
    Box::pin(async move {
        let task_runtime = Arc::clone(&runtime);
        let joined = runtime
            .tokio
            .spawn(async move { task_runtime.perform_activation(&id).await });
        joined
            .await
            .unwrap_or_else(|_| ActionFeedback::toast("Action failed"))
    })
}
pub(in crate::runtime_bridge) const SECONDARY_REENTRY: Duration = Duration::from_millis(400);
pub(in crate::runtime_bridge) fn secondary_slot_guard()
-> &'static Mutex<Option<(usize, std::time::Instant)>> {
    static GUARD: Mutex<Option<(usize, std::time::Instant)>> = Mutex::new(None);
    &GUARD
}
pub(crate) fn claim_secondary_slot_at(slot: usize, now: std::time::Instant) -> bool {
    let mut guard = lock_mutex(secondary_slot_guard());
    if let Some((previous, at)) = *guard
        && previous == slot
        && now.saturating_duration_since(at) < SECONDARY_REENTRY
    {
        return false;
    }
    *guard = Some((slot, now));
    true
}
pub(in crate::runtime_bridge) fn claim_secondary_slot(slot: usize) -> bool {
    claim_secondary_slot_at(slot, std::time::Instant::now())
}
#[cfg(test)]
pub(crate) fn reset_secondary_slot_guard() {
    *lock_mutex(secondary_slot_guard()) = None;
}
/// Runs one plugin-declared footer slot. A repeat of the same slot inside 400ms
/// is swallowed so a held `Alt+1`…`Alt+5` does not fire again.
pub fn activate_secondary_async(item_id: String, slot: usize) -> ActionFuture {
    if !claim_secondary_slot(slot) {
        return idle_action(String::new());
    }
    let runtime = install();
    Box::pin(async move {
        let task_runtime = Arc::clone(&runtime);
        let joined = runtime
            .tokio
            .spawn(async move { task_runtime.perform_secondary(&item_id, slot).await });
        joined
            .await
            .unwrap_or_else(|_| ActionFeedback::toast("Action failed"))
    })
}
/// Runs the inline toggle or the choice whose value matches `value`.
/// The host resolves the real [`ItemAction`] from the latest search. The UI
/// never supplies a command string.
pub fn activate_control_async(item_id: String, value: String) -> ActionFuture {
    let runtime = install();
    Box::pin(async move {
        let task_runtime = Arc::clone(&runtime);
        let joined = runtime
            .tokio
            .spawn(async move { task_runtime.perform_control(&item_id, &value).await });
        joined
            .await
            .unwrap_or_else(|_| ActionFeedback::toast("Action failed"))
    })
}
pub fn idle_action(message: impl Into<String>) -> ActionFuture {
    let message = message.into();
    Box::pin(async move { ActionFeedback::toast(message) })
}
impl SparkRuntime {
    pub(in crate::runtime_bridge) async fn execute_file_buffer(
        &self,
        query: &str,
        item_id: &str,
        action_id: &str,
        payload: &str,
    ) -> ActionFeedback {
        if action_id == "empty" {
            return ActionFeedback::toast("File buffer is empty");
        }
        if action_id == "no_match" {
            return ActionFeedback::toast("No buffered files match");
        }
        let outcome = match dispatch_buffer_action(&self.file_buffer, action_id, payload) {
            Ok(outcome) => outcome,
            Err(err) => return ActionFeedback::toast(format!("Buffer action failed: {err}")),
        };
        if let Some(text) = outcome.copy_text.as_deref()
            && let Err(err) = self.copy_text_inner(text)
        {
            return ActionFeedback::toast(format!("Copy failed: {err}"));
        }
        self.engine.record_activation(query, item_id);
        let toast = outcome.toast.unwrap_or_default();
        if parse_buffer_query(query).is_some() {
            let generation = self.begin_search();
            let search = self.finish_buffer_search(generation, query);
            ActionFeedback::refreshed(toast, search)
        } else {
            ActionFeedback::toast(toast)
        }
    }
}
impl SparkRuntime {
    pub(in crate::runtime_bridge) fn lookup(&self, id: &str) -> Option<(String, SearchItem)> {
        let latest = lock_mutex(&self.latest);
        let item = latest.items.iter().find(|item| item.id == id)?.clone();
        Some((latest.query.clone(), item))
    }
}
impl SparkRuntime {
    pub(in crate::runtime_bridge) async fn perform_activation(&self, id: &str) -> ActionFeedback {
        if let Some(slot) = parse_mark_slot_item_id(id) {
            let query = lock_mutex(&self.latest).query.clone();
            return self
                .execute_marks_action(&query, "jump", &slot.to_string())
                .await;
        }
        let Some((query, item)) = self.lookup(id) else {
            return ActionFeedback::toast("That result is no longer available");
        };
        let item_id = item.id.clone();
        self.execute_item_action(&query, &item_id, &item.primary_action, None)
            .await
    }
}
impl SparkRuntime {
    pub(in crate::runtime_bridge) async fn perform_secondary(
        &self,
        item_id: &str,
        slot: usize,
    ) -> ActionFeedback {
        if slot == 0
            && let Some(mark_slot) = parse_mark_slot_item_id(item_id)
        {
            let query = lock_mutex(&self.latest).query.clone();
            return self
                .execute_marks_action(&query, "remove", &mark_slot.to_string())
                .await;
        }
        let Some((query, item)) = self.lookup(item_id) else {
            return ActionFeedback::toast("That result is no longer available");
        };
        let Some(named) = item.secondary_actions.get(slot).cloned() else {
            return ActionFeedback::toast(String::new());
        };
        let named_id = named.id.clone();
        self.execute_item_action(&query, item_id, &named.action, Some(named_id.as_str()))
            .await
    }
}
impl SparkRuntime {
    pub(in crate::runtime_bridge) async fn perform_control(
        &self,
        item_id: &str,
        value: &str,
    ) -> ActionFeedback {
        let Some((query, item)) = self.lookup(item_id) else {
            return ActionFeedback::toast("That result is no longer available");
        };
        let Some(control) = item.control.clone() else {
            return ActionFeedback::toast(String::new());
        };
        let action = match control {
            ItemControl::Toggle { action, .. } => action,
            ItemControl::Choices { options, .. } => {
                let Some(choice) = options.into_iter().find(|choice| choice.value == value) else {
                    return ActionFeedback::toast("That option is no longer available");
                };
                choice.action
            }
        };
        self.execute_item_action(&query, item_id, &action, None)
            .await
    }
}
impl SparkRuntime {
    pub(in crate::runtime_bridge) async fn execute_item_action(
        &self,
        query: &str,
        item_id: &str,
        action: &ItemAction,
        named_id: Option<&str>,
    ) -> ActionFeedback {
        match action {
            ItemAction::OpenUrl { url } => {
                self.finish_external(query, item_id, self.open_url(url), "Opened")
            }
            ItemAction::OpenPath { path } => {
                self.finish_external(query, item_id, self.open_path(path), "Opened")
            }
            ItemAction::OpenWithApp { path, app } => {
                self.finish_external(query, item_id, open_with_app(app, path), "Opened")
            }
            ItemAction::RevealInFinder { path } => self.finish_external(
                query,
                item_id,
                self.reveal_path_inner(path),
                "Revealed in Finder",
            ),
            ItemAction::CopyText { text } => {
                self.finish_copy(query, item_id, text, &copy_toast(named_id, text, false))
            }
            ItemAction::CopyPath { path } => {
                self.finish_copy(query, item_id, path, &copy_toast(named_id, path, true))
            }
            ItemAction::PasteText { text } => self.paste_text(query, item_id, text).await,
            ItemAction::CompleteQuery { query: next } => self.complete_query(next.clone()).await,
            ItemAction::RunSystemCommand { command_id } => {
                match execute_system_command(command_id) {
                    Ok(toast) => {
                        self.engine.record_activation(query, item_id);
                        hide_launcher();
                        ActionFeedback::toast(toast)
                    }
                    Err(err) => ActionFeedback::toast(format!("Command failed: {err}")),
                }
            }
            ItemAction::ExecutePlugin {
                plugin_id,
                action_id,
                payload,
            } => {
                if plugin_id == file_buffer::FILE_BUFFER_PLUGIN_ID {
                    self.execute_file_buffer(query, item_id, action_id, payload)
                        .await
                } else if plugin_id == MARKS_PLUGIN_ID {
                    self.execute_marks_action(query, action_id, payload).await
                } else if plugin_id == "snippets" && action_id == "fill" {
                    self.snippet_fill_feedback(payload)
                } else {
                    self.execute_plugin(query, item_id, plugin_id, action_id, payload)
                        .await
                }
            }
            ItemAction::RequestOsPermission { permission_id } => {
                self.request_os_permission(query, permission_id).await
            }
        }
    }
}
impl SparkRuntime {
    pub(in crate::runtime_bridge) async fn request_os_permission(
        &self,
        query: &str,
        permission_id: &str,
    ) -> ActionFeedback {
        let zh = spark_core::is_zh_display_locale();
        let opened = spark_core::request_os_permission(permission_id)
            .map(|_| ())
            .map_err(|err| err.to_string());
        spark_core::invalidate_os_permission_cache();
        let plan = plan_os_permission_request(permission_id, opened, zh);
        if plan.close_launcher {
            hide_launcher();
        }
        if !plan.refresh_results {
            return ActionFeedback::toast(plan.toast);
        }
        let generation = self.begin_search();
        let search = self.search_snapshot(generation, query).await;
        ActionFeedback::refreshed(plan.toast, search)
    }
}
impl SparkRuntime {
    pub(in crate::runtime_bridge) fn finish_external(
        &self,
        query: &str,
        item_id: &str,
        result: anyhow::Result<()>,
        toast: &str,
    ) -> ActionFeedback {
        match result {
            Ok(()) => {
                self.engine.record_activation(query, item_id);
                hide_launcher();
                ActionFeedback::toast(toast)
            }
            Err(err) => ActionFeedback::toast(format!("{toast} failed: {err}")),
        }
    }
}
impl SparkRuntime {
    pub(in crate::runtime_bridge) fn finish_copy(
        &self,
        query: &str,
        item_id: &str,
        text: &str,
        toast: &str,
    ) -> ActionFeedback {
        match self.copy_text_inner(text) {
            Ok(()) => {
                self.engine.record_activation(query, item_id);
                ActionFeedback::toast(toast)
            }
            Err(err) => ActionFeedback::toast(format!("Copy failed: {err}")),
        }
    }
}
impl SparkRuntime {
    pub(in crate::runtime_bridge) async fn paste_text(
        &self,
        query: &str,
        item_id: &str,
        text: &str,
    ) -> ActionFeedback {
        if let Err(err) = self.copy_text_inner(text) {
            return ActionFeedback::toast(format!("Paste failed: {err}"));
        }
        self.engine.record_activation(query, item_id);
        hide_launcher();
        #[cfg(target_os = "macos")]
        {
            tokio::time::sleep(Duration::from_millis(160)).await;
            let _ = std::process::Command::new("/usr/bin/osascript")
                .arg("-e")
                .arg("tell application \"System Events\" to keystroke \"v\" using command down")
                .status();
            ActionFeedback::toast("Pasted")
        }
        #[cfg(not(target_os = "macos"))]
        {
            ActionFeedback::toast("Copied to clipboard")
        }
    }
}
impl SparkRuntime {
    pub(in crate::runtime_bridge) async fn complete_query(&self, next: String) -> ActionFeedback {
        let generation = self.begin_search();
        let search = self.search_snapshot(generation, &next).await;
        ActionFeedback::refreshed(String::new(), search)
    }
}
