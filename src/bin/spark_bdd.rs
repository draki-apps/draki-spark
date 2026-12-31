//! Isolated CLI for Draki Spark BDD scenarios.
//!
//! Every invocation receives its own `--config-dir` and `--data-dir` and talks to the
//! compiled launcher engine, built-in plugins, and WASM components. Nothing here is mocked.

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

const STATE_FILE: &str = "plugins_state.json";
const ACTIVATIONS_FILE: &str = "activations.json";
const DEFAULT_LIMIT: usize = 50;

struct CoreCapability {
    id: &'static str,
    name: &'static str,
    trigger: &'static str,
    triggers: &'static [&'static str],
    description: &'static str,
}

const CORE_CAPABILITIES: &[CoreCapability] = &[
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

struct Paths {
    config_dir: PathBuf,
    data_dir: PathBuf,
    plugins_dir: PathBuf,
}

enum Command {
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

struct PluginRuntime {
    config_dir: PathBuf,
    builtins: Arc<BuiltinPluginRegistry>,
    wasm: Arc<WasmPluginHost>,
    core_and_wasm: Mutex<BTreeMap<String, bool>>,
}

struct Session {
    runtime: Arc<PluginRuntime>,
    wasm: Arc<WasmPluginHost>,
}

#[derive(Serialize)]
struct PluginInfo {
    id: String,
    name: String,
    description: String,
    trigger: String,
    triggers: Vec<String>,
    category: String,
    enabled: bool,
}

#[derive(serde::Deserialize, serde::Serialize, Clone)]
struct ActivationEvent {
    query: String,
    item_id: String,
}

#[derive(serde::Deserialize, serde::Serialize, Default)]
struct ActivationLog {
    events: Vec<ActivationEvent>,
}

#[tokio::main]
async fn main() {
    match run().await {
        Ok(body) => println!("{body}"),
        Err(err) => {
            eprintln!("spark_bdd: {err:#}");
            std::process::exit(1);
        }
    }
}

async fn run() -> anyhow::Result<String> {
    let (paths, command) = parse_args()?;
    std::fs::create_dir_all(&paths.config_dir)
        .with_context(|| format!("create {}", paths.config_dir.display()))?;
    std::fs::create_dir_all(&paths.data_dir)
        .with_context(|| format!("create {}", paths.data_dir.display()))?;

    match command {
        Command::Search {
            query,
            limit,
            focused,
            frontmost_app,
        } => {
            let session = Session::open(&paths)?;
            let result =
                search_command(&session, &paths, &query, limit, focused, frontmost_app).await;
            session.close().await;
            result
        }
        Command::Execute {
            plugin,
            action,
            payload,
        } => {
            let session = Session::open(&paths)?;
            let result = execute_command(&session, &paths, &plugin, &action, &payload).await;
            session.close().await;
            result
        }
        Command::Toggle { id, enabled } => {
            let session = Session::open(&paths)?;
            let result = match session.runtime.set_enabled(&id, enabled) {
                Ok(()) => {
                    serde_json::to_string(&session.runtime.list()).context("encode plugin list")
                }
                Err(err) => Err(err),
            };
            session.close().await;
            result
        }
        Command::ListPlugins => {
            let session = Session::open(&paths)?;
            let listed =
                serde_json::to_string(&session.runtime.list()).context("encode plugin list");
            session.close().await;
            listed
        }
        Command::RecordClip { text, source_app } => {
            let store = open_clipboard(&paths)?;
            let recorded = store.record(&text, source_app.as_deref())?;
            Ok(serde_json::json!({ "recorded": recorded }).to_string())
        }
        Command::PinClip { id, pinned } => pin_clip(&paths, id, pinned),
        Command::HotkeyStatus => hotkey_status(&paths.config_dir),
        Command::SetHotkey { shortcut } => {
            let mut manager = HotkeySetupManager::load_or_default(&paths.config_dir);
            let status = manager.set_custom_hotkey(&shortcut)?;
            serde_json::to_string(&status).context("encode hotkey status")
        }
        Command::SetPluginHotkey {
            plugin,
            shortcut,
            enabled,
        } => {
            let mut store = PluginHotkeyStore::load_or_default(&paths.config_dir);
            store.set_binding(&plugin, &shortcut, enabled)?;
            serde_json::to_string(store.bindings()).context("encode plugin hotkeys")
        }
        Command::RecordActivation { query, item_id } => record_activation(&paths, &query, &item_id),
        Command::InspectSpotlight { plist_json } => {
            inspect_spotlight(&paths.config_dir, &plist_json)
        }
        Command::Preview { path } => {
            let preview = spark_core::preview_path(Path::new(&path));
            serde_json::to_string(&preview).context("encode file preview")
        }
    }
}

fn parse_args() -> anyhow::Result<(Paths, Command)> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut config_dir = None;
    let mut data_dir = None;
    let mut plugins_dir = None;
    let mut command: Option<String> = None;
    let mut options: BTreeMap<String, String> = BTreeMap::new();
    let mut focused = false;
    let mut index = 0;
    while index < args.len() {
        let arg = args[index].clone();
        if arg == "--config-dir" {
            config_dir = Some(PathBuf::from(next_value(&args, &mut index, &arg)?));
        } else if arg == "--data-dir" {
            data_dir = Some(PathBuf::from(next_value(&args, &mut index, &arg)?));
        } else if arg == "--plugins-dir" {
            plugins_dir = Some(PathBuf::from(next_value(&args, &mut index, &arg)?));
        } else if arg == "--focused-text" {
            focused = true;
        } else if let Some(name) = arg.strip_prefix("--") {
            let value = next_value(&args, &mut index, &arg)?;
            options.insert(name.to_string(), value);
        } else if command.is_none() {
            command = Some(arg);
        } else {
            bail!("unexpected argument `{arg}`");
        }
        index += 1;
    }

    let config_dir = config_dir.context("missing --config-dir")?;
    let data_dir = data_dir.context("missing --data-dir")?;
    let plugins_dir = plugins_dir.unwrap_or_else(default_plugins_dir);
    let command_name = command.context("missing subcommand")?;
    let command = build_command(&command_name, &mut options, focused)?;
    if !options.is_empty() {
        let names = options.keys().cloned().collect::<Vec<_>>().join(", ");
        bail!("unexpected option(s) for `{command_name}`: {names}");
    }
    Ok((
        Paths {
            config_dir,
            data_dir,
            plugins_dir,
        },
        command,
    ))
}

fn next_value(args: &[String], index: &mut usize, flag: &str) -> anyhow::Result<String> {
    if *index + 1 >= args.len() {
        bail!("missing value for {flag}");
    }
    *index += 1;
    Ok(args[*index].clone())
}

fn build_command(
    name: &str,
    options: &mut BTreeMap<String, String>,
    focused: bool,
) -> anyhow::Result<Command> {
    match name {
        "search" => Ok(Command::Search {
            query: take_raw(options, "query")?,
            limit: match options.remove("limit") {
                Some(value) => value.parse::<usize>().context("invalid --limit")?,
                None => DEFAULT_LIMIT,
            },
            focused,
            frontmost_app: options.remove("frontmost-app"),
        }),
        "execute" => Ok(Command::Execute {
            plugin: take_required(options, "plugin")?,
            action: take_required(options, "action")?,
            payload: take_raw(options, "payload")?,
        }),
        "toggle-plugin" => Ok(Command::Toggle {
            id: take_required(options, "id")?,
            enabled: parse_bool(&take_required(options, "enabled")?)?,
        }),
        "list-plugins" => Ok(Command::ListPlugins),
        "record-clip" => Ok(Command::RecordClip {
            text: take_raw(options, "text")?,
            source_app: options.remove("source-app"),
        }),
        "pin-clip" => Ok(Command::PinClip {
            id: take_required(options, "id")?
                .parse::<i64>()
                .context("invalid clipboard --id")?,
            pinned: parse_bool(&take_required(options, "pinned")?)?,
        }),
        "hotkey-status" => Ok(Command::HotkeyStatus),
        "set-hotkey" => Ok(Command::SetHotkey {
            shortcut: take_required(options, "shortcut")?,
        }),
        "set-plugin-hotkey" => Ok(Command::SetPluginHotkey {
            plugin: take_required(options, "plugin")?,
            shortcut: take_required(options, "shortcut")?,
            enabled: parse_bool(&take_required(options, "enabled")?)?,
        }),
        "record-activation" => Ok(Command::RecordActivation {
            query: take_required(options, "query")?,
            item_id: take_required(options, "item-id")?,
        }),
        "inspect-spotlight-plist" => Ok(Command::InspectSpotlight {
            plist_json: take_required(options, "plist-json")?,
        }),
        "preview" => Ok(Command::Preview {
            path: take_required(options, "path")?,
        }),
        other => bail!("unknown subcommand `{other}`"),
    }
}

fn take_required(options: &mut BTreeMap<String, String>, key: &str) -> anyhow::Result<String> {
    let value = take_raw(options, key)?;
    if value.trim().is_empty() {
        bail!("--{key} must not be empty");
    }
    Ok(value)
}

fn take_raw(options: &mut BTreeMap<String, String>, key: &str) -> anyhow::Result<String> {
    options
        .remove(key)
        .with_context(|| format!("missing --{key}"))
}

fn parse_bool(value: &str) -> anyhow::Result<bool> {
    match value {
        "true" => Ok(true),
        "false" => Ok(false),
        other => bail!("expected true or false, got `{other}`"),
    }
}

fn default_plugins_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("plugins")
}

impl Session {
    fn open(paths: &Paths) -> anyhow::Result<Self> {
        let wasm = Arc::new(WasmPluginHost::new(
            vec![paths.plugins_dir.clone()],
            paths.data_dir.join("wasm-cache"),
            paths.data_dir.clone(),
        )?);
        let runtime = Arc::new(PluginRuntime::new(
            paths.config_dir.clone(),
            Arc::clone(&wasm),
        ));
        Ok(Self { runtime, wasm })
    }

    async fn close(&self) {
        self.wasm.close().await;
    }
}

impl PluginRuntime {
    fn new(config_dir: PathBuf, wasm: Arc<WasmPluginHost>) -> Self {
        let builtins = Arc::new(BuiltinPluginRegistry::new(config_dir.clone()));
        let persisted = read_state_map(&config_dir.join(STATE_FILE));
        let mut core_and_wasm = BTreeMap::new();
        for capability in CORE_CAPABILITIES {
            let enabled = persisted.get(capability.id).copied().unwrap_or(true);
            core_and_wasm.insert(capability.id.to_string(), enabled);
        }
        for manifest in wasm.loaded_manifests() {
            let enabled = persisted.get(&manifest.id).copied().unwrap_or(true);
            core_and_wasm.insert(manifest.id.clone(), enabled);
            wasm.set_enabled(&manifest.id, enabled);
        }
        Self {
            config_dir,
            builtins,
            wasm,
            core_and_wasm: Mutex::new(core_and_wasm),
        }
    }

    fn apply_core(&self, engine: &SparkEngine) {
        let state = lock(&self.core_and_wasm);
        for capability in CORE_CAPABILITIES {
            let enabled = state.get(capability.id).copied().unwrap_or(true);
            engine.set_core_plugin_enabled(capability.id, enabled);
        }
    }

    fn set_enabled(&self, id: &str, enabled: bool) -> anyhow::Result<()> {
        if CORE_CAPABILITIES
            .iter()
            .any(|capability| capability.id == id)
        {
            lock(&self.core_and_wasm).insert(id.to_string(), enabled);
            return persist_state_entry(&self.config_dir.join(STATE_FILE), id, enabled);
        }
        if self.owns_builtin(id) {
            return self.builtins.set_enabled(id, enabled);
        }
        if self
            .wasm
            .loaded_manifests()
            .iter()
            .any(|manifest| manifest.id.eq_ignore_ascii_case(id))
        {
            lock(&self.core_and_wasm).insert(id.to_string(), enabled);
            persist_state_entry(&self.config_dir.join(STATE_FILE), id, enabled)?;
            self.wasm.set_enabled(id, enabled);
            return Ok(());
        }
        bail!("unknown plugin `{id}`");
    }

    fn list(&self) -> Vec<PluginInfo> {
        let state = lock(&self.core_and_wasm).clone();
        let mut plugins = Vec::new();
        for capability in CORE_CAPABILITIES {
            plugins.push(PluginInfo {
                id: capability.id.to_string(),
                name: capability.name.to_string(),
                description: capability.description.to_string(),
                trigger: capability.trigger.to_string(),
                triggers: capability
                    .triggers
                    .iter()
                    .map(|trigger| (*trigger).to_string())
                    .collect(),
                category: "core".to_string(),
                enabled: state.get(capability.id).copied().unwrap_or(true),
            });
        }
        for manifest in self.wasm.loaded_manifests() {
            let enabled = state
                .get(&manifest.id)
                .copied()
                .unwrap_or_else(|| self.wasm.is_enabled(&manifest.id));
            plugins.push(wasm_info(&manifest, enabled));
        }
        for builtin in self.builtins.list_plugins() {
            plugins.push(PluginInfo {
                id: builtin.id.clone(),
                name: builtin.name,
                description: builtin.description,
                trigger: builtin.trigger.clone(),
                triggers: vec![builtin.trigger],
                category: builtin.category,
                enabled: builtin.enabled,
            });
        }
        plugins
    }

    fn owns_builtin(&self, plugin_id: &str) -> bool {
        self.builtins
            .list_plugins()
            .iter()
            .any(|plugin| plugin.id.eq_ignore_ascii_case(plugin_id))
    }
}

impl AsyncPluginProvider for PluginRuntime {
    fn static_triggers(&self) -> Vec<PluginTriggerMeta> {
        let mut triggers = Vec::new();
        let mut seen = HashSet::new();
        for meta in self.wasm.static_triggers() {
            if seen.insert(meta.trigger.to_ascii_lowercase()) {
                triggers.push(meta);
            }
        }
        for meta in self.builtins.static_triggers() {
            if seen.insert(meta.trigger.to_ascii_lowercase()) {
                triggers.push(meta);
            }
        }
        triggers
    }

    fn query<'a>(
        &'a self,
        ctx: QueryContext,
        cancel: CancellationToken,
    ) -> Pin<Box<dyn Future<Output = Vec<SearchItem>> + Send + 'a>> {
        let builtins = Arc::clone(&self.builtins);
        let wasm = Arc::clone(&self.wasm);
        Box::pin(async move {
            if cancel.is_cancelled() {
                return Vec::new();
            }
            let mut tasks = JoinSet::new();
            let builtin_ctx = ctx.clone();
            let builtin_cancel = cancel.clone();
            tasks.spawn(async move {
                tokio::select! {
                    biased;
                    _ = builtin_cancel.cancelled() => Vec::new(),
                    items = builtins.query(builtin_ctx, builtin_cancel.clone()) => items,
                }
            });
            let wasm_ctx = ctx;
            let wasm_cancel = cancel.clone();
            tasks.spawn(async move {
                tokio::select! {
                    biased;
                    _ = wasm_cancel.cancelled() => Vec::new(),
                    items = wasm.query(wasm_ctx, wasm_cancel.clone()) => items,
                }
            });
            let mut items = Vec::new();
            loop {
                tokio::select! {
                    biased;
                    _ = cancel.cancelled() => {
                        tasks.abort_all();
                        return Vec::new();
                    }
                    joined = tasks.join_next() => {
                        match joined {
                            Some(Ok(batch)) => items.extend(batch),
                            Some(Err(_)) => {}
                            None => break,
                        }
                    }
                }
            }
            items
        })
    }

    fn execute<'a>(
        &'a self,
        plugin_id: &'a str,
        action_id: &'a str,
        payload: &'a str,
        cancel: CancellationToken,
    ) -> Pin<Box<dyn Future<Output = anyhow::Result<PluginActionOutcome>> + Send + 'a>> {
        let builtins = Arc::clone(&self.builtins);
        let wasm = Arc::clone(&self.wasm);
        let plugin_id = plugin_id.to_owned();
        let action_id = action_id.to_owned();
        let payload = payload.to_owned();
        let builtin = self.owns_builtin(&plugin_id);
        Box::pin(async move {
            if cancel.is_cancelled() {
                bail!("cancelled");
            }
            if builtin {
                return builtins
                    .execute(&plugin_id, &action_id, &payload, cancel)
                    .await;
            }
            wasm.execute(&plugin_id, &action_id, &payload, cancel).await
        })
    }
}

fn wasm_info(manifest: &PluginManifest, enabled: bool) -> PluginInfo {
    let triggers = manifest
        .to_trigger_metas()
        .into_iter()
        .map(|meta| meta.trigger)
        .collect();
    PluginInfo {
        id: manifest.id.clone(),
        name: manifest.name.clone(),
        description: manifest.description.clone(),
        trigger: manifest.trigger.clone(),
        triggers,
        category: "wasm".to_string(),
        enabled,
    }
}

async fn search_command(
    session: &Session,
    paths: &Paths,
    query: &str,
    limit: usize,
    focused: bool,
    frontmost_app: Option<String>,
) -> anyhow::Result<String> {
    let engine = open_engine(session, paths)?;
    replay_activations(&engine, &paths.data_dir.join(ACTIVATIONS_FILE));
    let summon = SummonContext {
        focused_in_text_input: focused,
        frontmost_app,
        ..SummonContext::default()
    };
    let response: QueryResponse = engine.search_with_context(query, limit, &summon).await;
    serde_json::to_string(&response).context("encode search response")
}

async fn execute_command(
    session: &Session,
    paths: &Paths,
    plugin: &str,
    action: &str,
    payload: &str,
) -> anyhow::Result<String> {
    let engine = open_engine(session, paths)?;
    let outcome = engine
        .execute_plugin_action(plugin, action, payload)
        .await?;
    serde_json::to_string(&outcome).context("encode plugin action")
}

fn open_engine(session: &Session, paths: &Paths) -> anyhow::Result<SparkEngine> {
    let clipboard = Arc::new(open_clipboard(paths)?);
    let provider = Arc::clone(&session.runtime) as Arc<dyn AsyncPluginProvider>;
    let engine = SparkEngine::new(clipboard, provider);
    session.runtime.apply_core(&engine);
    Ok(engine)
}

fn open_clipboard(paths: &Paths) -> anyhow::Result<ClipboardStore> {
    ClipboardStore::open(&paths.data_dir.join("clipboard.sqlite"))
}

fn pin_clip(paths: &Paths, id: i64, pinned: bool) -> anyhow::Result<String> {
    let store = open_clipboard(paths)?;
    let needle = format!("clipboard:{id}");
    let items = store.search("", 1_000)?;
    let Some(item) = items.iter().find(|item| item.id == needle) else {
        bail!("clipboard entry {id} was not found");
    };
    let currently = item.badge.as_deref() == Some("Pinned");
    let now = if currently == pinned {
        currently
    } else {
        store.toggle_pin(id)?
    };
    Ok(serde_json::json!({ "id": id, "pinned": now }).to_string())
}

fn hotkey_status(config_dir: &Path) -> anyhow::Result<String> {
    let manager = HotkeySetupManager::load_or_default(config_dir);
    let status = manager.inspect_status();
    let store = PluginHotkeyStore::load_or_default(config_dir);
    serde_json::to_string(&serde_json::json!({
        "active_hotkey": status.active_hotkey,
        "needs_onboarding": status.needs_onboarding,
        "strategy": status.strategy,
        "macos_spotlight_enabled": status.macos_spotlight_enabled,
        "input_source_conflict": status.input_source_conflict,
        "spotlight_disabled_by_spark": status.spotlight_disabled_by_spark,
        "guidance": status.guidance,
        "plugin_hotkeys": store.bindings(),
    }))
    .context("encode hotkey status")
}

fn record_activation(paths: &Paths, query: &str, item_id: &str) -> anyhow::Result<String> {
    let path = paths.data_dir.join(ACTIVATIONS_FILE);
    let mut log = load_activations(&path);
    log.events.push(ActivationEvent {
        query: query.to_string(),
        item_id: item_id.to_string(),
    });
    save_activations(&path, &log)?;
    let usage_count = log
        .events
        .iter()
        .filter(|event| event.item_id == item_id)
        .count();
    Ok(serde_json::json!({
        "query": query,
        "item_id": item_id,
        "usage_count": usage_count,
    })
    .to_string())
}

fn replay_activations(engine: &SparkEngine, path: &Path) {
    for event in &load_activations(path).events {
        engine.record_activation(&event.query, &event.item_id);
    }
}

fn load_activations(path: &Path) -> ActivationLog {
    let Ok(bytes) = std::fs::read(path) else {
        return ActivationLog::default();
    };
    serde_json::from_slice(&bytes).unwrap_or_default()
}

fn save_activations(path: &Path, log: &ActivationLog) -> anyhow::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let body = serde_json::to_vec_pretty(log).context("encode activations")?;
    std::fs::write(path, body).with_context(|| format!("write {}", path.display()))
}

fn inspect_spotlight(config_dir: &Path, plist_json: &str) -> anyhow::Result<String> {
    let manager = HotkeySetupManager::load_or_default(config_dir);
    let status = manager.inspect_document(plist_json)?;
    serde_json::to_string(&status).context("encode spotlight inspection")
}

fn read_state_map(path: &Path) -> BTreeMap<String, bool> {
    let Ok(bytes) = std::fs::read(path) else {
        return BTreeMap::new();
    };
    let Ok(value) = serde_json::from_slice::<Value>(&bytes) else {
        return BTreeMap::new();
    };
    let Some(map) = value.as_object() else {
        return BTreeMap::new();
    };
    map.iter()
        .filter_map(|(key, val)| val.as_bool().map(|flag| (key.clone(), flag)))
        .collect()
}

fn persist_state_entry(path: &Path, id: &str, enabled: bool) -> anyhow::Result<()> {
    let mut merged: BTreeMap<String, Value> = std::fs::read(path)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default();
    merged.insert(id.to_string(), Value::Bool(enabled));
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let bytes = serde_json::to_vec_pretty(&merged).context("encode plugin toggles")?;
    let file_name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| STATE_FILE.to_string());
    let temporary = path.with_file_name(format!("{file_name}.tmp"));
    std::fs::write(&temporary, bytes).with_context(|| format!("write {}", temporary.display()))?;
    if let Err(err) = std::fs::rename(&temporary, path) {
        let _removed = std::fs::remove_file(&temporary);
        return Err(err).with_context(|| format!("rename {}", path.display()));
    }
    Ok(())
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().expect("spark_bdd mutex poisoned")
}
