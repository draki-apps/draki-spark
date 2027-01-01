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
use super::preview::*;
use super::runtime::*;
use super::search::*;
use super::summon::*;
use super::triggers::*;
use super::types::*;
use super::{commit_after_debounce, debounce_delay_for_query, supersede_debounce};

impl SparkRuntime {
    pub(in crate::runtime_bridge) fn snippet_fill_feedback(&self, id: &str) -> ActionFeedback {
        let Some(snippet) = self.hub.get_snippet(id) else {
            return ActionFeedback::toast("Snippet was not found");
        };
        if !spark_plugins_builtin::has_snippet_placeholders(&snippet.body) {
            return ActionFeedback::toast(format!("Snippet {} has no fields", snippet.name));
        }
        let fields = spark_plugins_builtin::parse_snippet_placeholders(&snippet.body)
            .into_iter()
            .take(6)
            .map(|field| SnippetFillField {
                index: field.index,
                label: field.label,
                value: field.default_value,
            })
            .collect();
        ActionFeedback {
            snippet_fill_id: snippet.id,
            snippet_fill_name: snippet.name,
            snippet_fill_body: snippet.body,
            snippet_fill_clipboard: self.read_os_clipboard().unwrap_or_default(),
            snippet_fill_fields: fields,
            ..ActionFeedback::toast(String::new())
        }
    }
}
impl SparkRuntime {
    pub(in crate::runtime_bridge) async fn execute_plugin(
        &self,
        query: &str,
        item_id: &str,
        plugin_id: &str,
        action_id: &str,
        payload: &str,
    ) -> ActionFeedback {
        let guard_focus = restarts_dock_or_finder(plugin_id, action_id, payload);
        if guard_focus {
            crate::window_focus::suppress_auto_hide_for(Duration::from_secs(2));
        }
        let executed = self
            .engine
            .execute_plugin_action(plugin_id, action_id, payload)
            .await;
        if guard_focus {
            refocus_launcher();
        }
        match executed {
            Ok(outcome) => self.finish_plugin_outcome(query, item_id, outcome).await,
            Err(err) => ActionFeedback::toast(format!("Plugin action failed: {err}")),
        }
    }
}
impl SparkRuntime {
    pub(in crate::runtime_bridge) async fn finish_plugin_outcome(
        &self,
        query: &str,
        item_id: &str,
        outcome: PluginActionOutcome,
    ) -> ActionFeedback {
        if let Some(text) = outcome.copy_text.as_deref()
            && let Err(err) = self.copy_text_inner(text)
        {
            return ActionFeedback::toast(format!("Copy failed: {err}"));
        }
        if let Some(url) = outcome.open_url.as_deref()
            && let Err(err) = self.open_url(url)
        {
            return ActionFeedback::toast(format!("Open failed: {err}"));
        }
        self.engine.record_activation(query, item_id);
        if outcome.close_launcher {
            hide_launcher();
        }
        if let Some(next) = outcome.replace_query {
            let mut feedback = self.complete_query(next).await;
            if let Some(toast) = outcome.toast {
                feedback.toast = toast;
            }
            return feedback;
        }
        if outcome.refresh_results {
            let generation = self.begin_search();
            let search = self.search_snapshot(generation, query).await;
            return ActionFeedback::refreshed(outcome.toast.unwrap_or_default(), search);
        }
        ActionFeedback::toast(outcome.toast.unwrap_or_default())
    }
}
