//! Isolated CLI for Draki Spark BDD scenarios.
//!
//! Every invocation receives its own `--config-dir` and `--data-dir` and talks to the
//! compiled launcher engine, built-in plugins, and WASM components. Nothing here is mocked.

mod commands;
mod model;
mod parse;
mod runtime;

use std::path::Path;

use anyhow::Context;
use spark_core::{HotkeySetupManager, PluginHotkeyStore};

use crate::commands::*;
use crate::model::*;
use crate::parse::*;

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
