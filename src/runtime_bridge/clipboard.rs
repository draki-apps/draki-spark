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

impl SparkRuntime {
    pub(in crate::runtime_bridge) fn spawn_clipboard_watcher(self: &Arc<Self>) {
        let runtime = Arc::clone(self);
        let shutdown = self.scope.token();
        let _guard = self.tokio.enter();
        self.scope.spawn(async move {
            tokio::select! {
                biased;
                _ = shutdown.cancelled() => {}
                _ = runtime.watch_clipboard() => {}
            }
        });
    }
}
impl SparkRuntime {
    pub(in crate::runtime_bridge) async fn watch_clipboard(&self) {
        let mut last = self.read_os_clipboard().unwrap_or_default();
        let mut quiet_polls = 0u32;
        let mut last_change = pasteboard_change_count();
        let mut last_image_at = std::time::Instant::now();
        loop {
            let delay = if quiet_polls >= 10 {
                CLIPBOARD_POLL_IDLE
            } else {
                CLIPBOARD_POLL_FAST
            };
            tokio::time::sleep(delay).await;
            if !self.hub.is_core_enabled("clipboard") {
                quiet_polls = quiet_polls.saturating_add(1);
                continue;
            }
            self.poll_clipboard_image(&mut last_change, &mut last_image_at);
            let Ok(text) = self.read_os_clipboard() else {
                quiet_polls = quiet_polls.saturating_add(1);
                continue;
            };
            if text.is_empty() || text == last {
                quiet_polls = quiet_polls.saturating_add(1);
                continue;
            }
            quiet_polls = 0;
            last = text.clone();
            if let Err(err) = self.engine.clipboard().record(&text, None) {
                eprintln!("spark: clipboard history: {err}");
            }
        }
    }
}
impl SparkRuntime {
    pub(in crate::runtime_bridge) fn poll_clipboard_image(
        &self,
        last_change: &mut Option<isize>,
        last_image_at: &mut std::time::Instant,
    ) {
        let change = pasteboard_change_count();
        if !clipboard_image_due(*last_change, change, last_image_at.elapsed()) {
            return;
        }
        *last_change = change;
        *last_image_at = std::time::Instant::now();
        self.ingest_clipboard_image();
    }
}
impl SparkRuntime {
    pub(in crate::runtime_bridge) fn ingest_clipboard_image(&self) {
        let Some((bytes, width, height)) = spark_core::ocr::read_clipboard_png() else {
            return;
        };
        let source = self.clipboard_source_name();
        let store = Arc::clone(self.engine.clipboard());
        match record_new_clipboard_image(&store, &bytes, width, height, source.as_deref()) {
            Ok(Some((id, path))) => {
                let cancel = self.scope.token().child_token();
                let store = Arc::clone(&store);
                self.scope.spawn(async move {
                    match spark_core::ocr::recognize_text_async(path, cancel).await {
                        Ok(text) if !text.trim().is_empty() => {
                            if let Err(err) = store.update_ocr_text(id, &text) {
                                eprintln!("spark: clipboard ocr: {err}");
                            }
                        }
                        Ok(_) => {}
                        Err(err) => eprintln!("spark: clipboard ocr: {err}"),
                    }
                });
            }
            Ok(None) => {}
            Err(err) => eprintln!("spark: clipboard image: {err}"),
        }
    }
}
impl SparkRuntime {
    pub(in crate::runtime_bridge) fn clipboard_source_name(&self) -> Option<String> {
        if let Some(app) = crate::window_focus::external_frontmost_app()
            && let Some(name) = app.name.filter(|name| !name.is_empty())
        {
            return Some(name);
        }
        lock_mutex(&self.clipboard_source_app).clone()
    }
}
