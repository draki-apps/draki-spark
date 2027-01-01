#![allow(unused_imports)]
use std::collections::{BTreeMap, HashSet};
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard};

use anyhow::{Context, bail};
use serde::Serialize;
use serde_json::Value;
use spark_core::{
    AsyncClose, AsyncPluginProvider, ClipboardStore, HotkeySetupManager, PluginActionOutcome,
    PluginHotkeyStore, PluginTriggerMeta, QueryContext, QueryResponse, SearchItem, SparkEngine,
    SummonContext,
};
use spark_plugin_host::{PluginManifest, WasmPluginHost};
use spark_plugins_builtin::BuiltinPluginRegistry;
use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;

use super::commands::*;
use super::parse::*;
use super::runtime::*;

pub(crate) const STATE_FILE: &str = "plugins_state.json";
pub(crate) const ACTIVATIONS_FILE: &str = "activations.json";
pub(crate) const DEFAULT_LIMIT: usize = 50;
pub(crate) struct CoreCapability {
    pub(crate) id: &'static str,
    pub(crate) name: &'static str,
    pub(crate) trigger: &'static str,
    pub(crate) triggers: &'static [&'static str],
    pub(crate) description: &'static str,
}
pub(crate) const CORE_CAPABILITIES: &[CoreCapability] = &[
    CoreCapability {
        id: "web-search",
        name: "Web Search",
        trigger: "gg / ddg",
        triggers: &["gg", "ddg", "gh", "wiki", "yt"],
        description: "Instant Google, DuckDuckGo, GitHub, Wikipedia, and YouTube web triggers",
    },
    CoreCapability {
        id: "calculator",
        name: "Calculator & Units",
        trigger: "=",
        triggers: &["="],
        description: "Inline math, currency, unit conversions, and programmer bases via Numbat",
    },
    CoreCapability {
        id: "clipboard",
        name: "Clipboard History",
        trigger: "cb",
        triggers: &["cb"],
        description: "Searchable local SQLite clipboard history with password-manager exclusion",
    },
    CoreCapability {
        id: "files",
        name: "File Search",
        trigger: "f / ~",
        triggers: &["f", "/", "~"],
        description: "Spotlight and filesystem search with live directory browsing",
    },
];
pub(crate) struct Paths {
    pub(crate) config_dir: PathBuf,
    pub(crate) data_dir: PathBuf,
    pub(crate) plugins_dir: PathBuf,
}
pub(crate) enum Command {
    Search {
        query: String,
        limit: usize,
        focused: bool,
        frontmost_app: Option<String>,
    },
    Execute {
        plugin: String,
        action: String,
        payload: String,
    },
    Toggle {
        id: String,
        enabled: bool,
    },
    ListPlugins,
    RecordClip {
        text: String,
        source_app: Option<String>,
    },
    PinClip {
        id: i64,
        pinned: bool,
    },
    HotkeyStatus,
    SetHotkey {
        shortcut: String,
    },
    SetPluginHotkey {
        plugin: String,
        shortcut: String,
        enabled: bool,
    },
    RecordActivation {
        query: String,
        item_id: String,
    },
    InspectSpotlight {
        plist_json: String,
    },
    Preview {
        path: String,
    },
}
pub(crate) struct PluginRuntime {
    pub(crate) config_dir: PathBuf,
    pub(crate) builtins: Arc<BuiltinPluginRegistry>,
    pub(crate) wasm: Arc<WasmPluginHost>,
    pub(crate) core_and_wasm: Mutex<BTreeMap<String, bool>>,
}
pub(crate) struct Session {
    pub(crate) runtime: Arc<PluginRuntime>,
    pub(crate) wasm: Arc<WasmPluginHost>,
}
#[derive(Serialize)]
pub(crate) struct PluginInfo {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) description: String,
    pub(crate) trigger: String,
    pub(crate) triggers: Vec<String>,
    pub(crate) category: String,
    pub(crate) enabled: bool,
}
#[derive(serde::Deserialize, serde::Serialize, Clone)]
pub(crate) struct ActivationEvent {
    pub(crate) query: String,
    pub(crate) item_id: String,
}
#[derive(serde::Deserialize, serde::Serialize, Default)]
pub(crate) struct ActivationLog {
    pub(crate) events: Vec<ActivationEvent>,
}
