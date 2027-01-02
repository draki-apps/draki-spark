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
use super::search::*;
use super::summon::*;
use super::triggers::*;
use super::types::*;
use super::{commit_after_debounce, debounce_delay_for_query, supersede_debounce};

pub(in crate::runtime_bridge) fn build_tokio_runtime() -> tokio::runtime::Runtime {
    crate::allocator::DesktopAllocator::build_runtime().expect("spark tokio runtime")
}

pub(in crate::runtime_bridge) static RUNTIME: OnceLock<Arc<SparkRuntime>> = OnceLock::new();
pub(in crate::runtime_bridge) static APP_HANDLE: OnceLock<AppHandle> = OnceLock::new();
pub(in crate::runtime_bridge) static LAUNCHER_VISIBLE: AtomicBool = AtomicBool::new(true);
pub(in crate::runtime_bridge) static PREVIEW_GEN: AtomicU64 = AtomicU64::new(0);
pub(in crate::runtime_bridge) struct LatestSearch {
    pub(in crate::runtime_bridge) generation: u64,
    pub(in crate::runtime_bridge) query: String,
    pub(in crate::runtime_bridge) items: Vec<SearchItem>,
}
pub struct SparkRuntime {
    pub(in crate::runtime_bridge) tokio: tokio::runtime::Runtime,
    pub(in crate::runtime_bridge) updater: Arc<crate::updater::SparkUpdater>,
    pub(in crate::runtime_bridge) autostart: Arc<crate::autostart::SparkAutostart>,
    pub(in crate::runtime_bridge) engine: SparkEngine,
    pub(in crate::runtime_bridge) hub: Arc<PluginHub>,
    pub(in crate::runtime_bridge) opener: Mutex<OpenerPlugin>,
    pub(in crate::runtime_bridge) clipboard_io: Mutex<Option<OsClipboard>>,
    #[cfg(test)]
    pub(in crate::runtime_bridge) test_clipboard: Mutex<String>,
    pub(in crate::runtime_bridge) hotkeys: Mutex<HotkeySetupManager>,
    pub(in crate::runtime_bridge) plugin_hotkeys: Mutex<PluginHotkeyStore>,
    pub(in crate::runtime_bridge) summon_ctx: Mutex<SummonContext>,
    pub(in crate::runtime_bridge) pending_summon: Mutex<Option<PendingSummon>>,
    pub(in crate::runtime_bridge) pending_browser: Mutex<Option<PendingBrowserProbe>>,
    pub(in crate::runtime_bridge) browser_probe_epoch: AtomicU64,
    pub(in crate::runtime_bridge) scope: TaskScope,
    pub(in crate::runtime_bridge) latest: Mutex<LatestSearch>,
    pub(in crate::runtime_bridge) preview_cancel: Mutex<Option<CancellationToken>>,
    pub(in crate::runtime_bridge) search_debounce_cancel: Mutex<Option<CancellationToken>>,
    pub(in crate::runtime_bridge) search_flight: tokio::sync::Mutex<()>,
    pub(in crate::runtime_bridge) token_marker: PathBuf,
    pub(in crate::runtime_bridge) file_buffer: Mutex<FileBuffer>,
    pub(in crate::runtime_bridge) query_history: Arc<spark_core::QueryHistoryStore>,
    pub(in crate::runtime_bridge) clipboard_source_app: Mutex<Option<String>>,
}
impl Drop for SparkRuntime {
    fn drop(&mut self) {
        self.scope.cancel();
    }
}
impl SparkRuntime {
    pub(in crate::runtime_bridge) fn boot() -> Self {
        let tokio = build_tokio_runtime();

        let config_dir = spark_config_dir();
        let data_dir = spark_data_dir();
        let _ = std::fs::create_dir_all(&config_dir);
        let _ = std::fs::create_dir_all(&data_dir);
        let prefs = spark_core::AppPreferences::load_or_default(&config_dir);
        let locale = prefs.effective_locale();
        spark_core::set_display_locale(locale);
        let history_cfg = spark_core::QueryHistoryConfig {
            max_entries: spark_core::history::DEFAULT_MAX_ENTRIES,
            enabled: prefs.query_history_enabled,
        };
        let query_history = match spark_core::QueryHistoryStore::open_with_config(
            &data_dir.join("query_history.sqlite"),
            history_cfg.clone(),
        ) {
            Ok(store) => Arc::new(store),
            Err(err) => {
                eprintln!("spark: query history database unavailable ({err}); using memory");
                Arc::new(spark_core::QueryHistoryStore::in_memory_with_config(
                    history_cfg,
                ))
            }
        };

        let clipboard = match ClipboardStore::open(&data_dir.join("clipboard.sqlite")) {
            Ok(store) => Arc::new(store),
            Err(err) => {
                eprintln!("spark: clipboard database unavailable ({err}); using memory");
                Arc::new(ClipboardStore::open_in_memory().expect("in-memory clipboard database"))
            }
        };

        let cache_dir = data_dir.join("wasm-cache");
        let plugin_data_dir = data_dir.join("plugin-data");
        let _ = std::fs::create_dir_all(&cache_dir);
        let _ = std::fs::create_dir_all(&plugin_data_dir);
        let wasm_host = {
            let _runtime = tokio.enter();
            match WasmPluginHost::new(plugin_directories(), cache_dir, plugin_data_dir) {
                Ok(host) => Some(Arc::new(host)),
                Err(err) => {
                    eprintln!("spark: wasm plugins unavailable: {err}");
                    None
                }
            }
        };

        let hub = Arc::new(PluginHub::new(config_dir.clone(), wasm_host));
        #[cfg(not(test))]
        {
            // Compile context-provider plugins now so the first terminal summon stays fast.
            let _runtime = tokio.enter();
            hub.warm_context_providers();
        }
        let engine = SparkEngine::new(clipboard, Arc::clone(&hub) as Arc<dyn AsyncPluginProvider>);
        hub.apply_core_states(&engine);
        let updater = Arc::new(
            crate::updater::SparkUpdater::with_default_manifest()
                .expect("spark updater configuration"),
        );
        let autostart = Arc::new(build_runtime_autostart());
        if let Some(handle) = APP_HANDLE.get().cloned() {
            updater.attach_app_handle(handle.clone());
            autostart.attach_app_handle(handle);
        }

        let clipboard_io = Mutex::new(match ClipboardPlugin::system() {
            Ok(plugin) => Some(plugin),
            Err(err) => {
                eprintln!("spark: system clipboard unavailable: {err}");
                None
            }
        });

        Self {
            tokio,
            updater,
            autostart,
            engine,
            hub,
            opener: Mutex::new(OpenerPlugin::system()),
            clipboard_io,
            #[cfg(test)]
            test_clipboard: Mutex::new(String::new()),
            hotkeys: Mutex::new(HotkeySetupManager::load_or_default(&config_dir)),
            plugin_hotkeys: Mutex::new(PluginHotkeyStore::load_or_default(&config_dir)),
            summon_ctx: Mutex::new(SummonContext::default()),
            pending_summon: Mutex::new(None),
            pending_browser: Mutex::new(None),
            browser_probe_epoch: AtomicU64::new(0),
            scope: TaskScope::new(),
            latest: Mutex::new(LatestSearch {
                generation: 0,
                query: String::new(),
                items: Vec::new(),
            }),
            preview_cancel: Mutex::new(None),
            search_debounce_cancel: Mutex::new(None),
            search_flight: tokio::sync::Mutex::new(()),
            token_marker: data_dir.join("github-token.present"),
            file_buffer: Mutex::new(FileBuffer::new()),
            query_history,
            clipboard_source_app: Mutex::new(None),
        }
    }
}
impl SparkRuntime {
    pub(in crate::runtime_bridge) fn open_url(&self, url: &str) -> anyhow::Result<()> {
        let opener = lock_mutex(&self.opener);
        opener.open_url(url)?;
        Ok(())
    }
}
impl SparkRuntime {
    pub(in crate::runtime_bridge) fn open_path(&self, path: &str) -> anyhow::Result<()> {
        let opener = lock_mutex(&self.opener);
        opener.open_path(Path::new(path))?;
        Ok(())
    }
}
impl SparkRuntime {
    pub(in crate::runtime_bridge) fn reveal_path_inner(&self, path: &str) -> anyhow::Result<()> {
        let opener = lock_mutex(&self.opener);
        opener.reveal_path(Path::new(path))?;
        Ok(())
    }
}
impl SparkRuntime {
    pub(in crate::runtime_bridge) fn copy_text_inner(&self, text: &str) -> anyhow::Result<()> {
        let wrote_os = {
            let guard = lock_mutex(&self.clipboard_io);
            if let Some(clipboard) = guard.as_ref() {
                clipboard.write_text(text)?;
                true
            } else {
                false
            }
        };
        if !wrote_os {
            #[cfg(test)]
            {
                *lock_mutex(&self.test_clipboard) = text.to_owned();
            }
            #[cfg(not(test))]
            {
                anyhow::bail!("clipboard is unavailable");
            }
        }
        if self.hub.is_core_enabled("clipboard") {
            let _ = self.engine.clipboard().record(text, Some("Spark"));
        }
        Ok(())
    }
}
impl SparkRuntime {
    pub(in crate::runtime_bridge) fn read_os_clipboard(&self) -> anyhow::Result<String> {
        let clipboard = lock_mutex(&self.clipboard_io);
        if let Some(clipboard) = clipboard.as_ref() {
            return Ok(clipboard.read_text()?);
        }
        drop(clipboard);
        #[cfg(test)]
        {
            return Ok(lock_mutex(&self.test_clipboard).clone());
        }
        #[cfg(not(test))]
        anyhow::bail!("clipboard is unavailable");
    }
}
impl SparkRuntime {
    pub(in crate::runtime_bridge) fn hotkey_view(&self) -> HotkeyView {
        self.with_hotkeys(|manager| view_from_status(manager.inspect_status()))
    }
}
impl SparkRuntime {
    pub(in crate::runtime_bridge) fn with_hotkeys<T>(
        &self,
        operation: impl FnOnce(&mut HotkeySetupManager) -> T,
    ) -> T {
        let mut manager = lock_mutex(&self.hotkeys);
        operation(&mut manager)
    }
}

fn build_runtime_autostart() -> crate::autostart::SparkAutostart {
    build_runtime_autostart_for(crate::session_mode::SessionPolicy::from_env())
}

pub(crate) fn build_runtime_autostart_for(
    policy: crate::session_mode::SessionPolicy,
) -> crate::autostart::SparkAutostart {
    if policy.use_in_memory_autostart {
        crate::autostart::SparkAutostart::in_memory()
    } else {
        crate::autostart::SparkAutostart::system()
    }
}

#[cfg(test)]
mod runtime_autostart_tests {
    use super::build_runtime_autostart_for;
    use crate::session_mode::{DEVTOOLS_ENV, HEADLESS_TEST_ENV, SessionPolicy};

    #[test]
    fn devtools_alone_selects_system_autostart_while_headless_selects_in_memory() {
        let devtools_only =
            SessionPolicy::from_lookup(false, |key| (key == DEVTOOLS_ENV).then(|| "1".to_string()));
        let system_autostart = build_runtime_autostart_for(devtools_only);
        assert!(!system_autostart.is_in_memory());

        let headless_only = SessionPolicy::from_lookup(false, |key| {
            (key == HEADLESS_TEST_ENV).then(|| "1".to_string())
        });
        let hermetic_autostart = build_runtime_autostart_for(headless_only);
        assert!(hermetic_autostart.is_in_memory());

        let unit_test_default = SessionPolicy::from_lookup(true, |_| None);
        assert!(build_runtime_autostart_for(unit_test_default).is_in_memory());
    }
}
