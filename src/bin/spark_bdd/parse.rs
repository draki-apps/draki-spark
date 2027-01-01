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
use super::model::*;
use super::runtime::*;

pub(crate) fn parse_args() -> anyhow::Result<(Paths, Command)> {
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
pub(crate) fn next_value(args: &[String], index: &mut usize, flag: &str) -> anyhow::Result<String> {
    if *index + 1 >= args.len() {
        bail!("missing value for {flag}");
    }
    *index += 1;
    Ok(args[*index].clone())
}
pub(crate) fn build_command(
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
pub(crate) fn take_required(
    options: &mut BTreeMap<String, String>,
    key: &str,
) -> anyhow::Result<String> {
    let value = take_raw(options, key)?;
    if value.trim().is_empty() {
        bail!("--{key} must not be empty");
    }
    Ok(value)
}
pub(crate) fn take_raw(
    options: &mut BTreeMap<String, String>,
    key: &str,
) -> anyhow::Result<String> {
    options
        .remove(key)
        .with_context(|| format!("missing --{key}"))
}
pub(crate) fn parse_bool(value: &str) -> anyhow::Result<bool> {
    match value {
        "true" => Ok(true),
        "false" => Ok(false),
        other => bail!("expected true or false, got `{other}`"),
    }
}
pub(crate) fn default_plugins_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("plugins")
}
