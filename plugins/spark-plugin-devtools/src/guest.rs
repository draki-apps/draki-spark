use std::time::{SystemTime, UNIX_EPOCH};

use super::commands::{DevHit, command_is_uuid, run_dev};

wit_bindgen::generate!({
    path: "../../crates/spark-plugin-host/wit",
    world: "spark-plugin",
});

use draki::spark_plugin::host;
use draki::spark_plugin::types::{ActionKind, ItemAction};

struct DevtoolsPlugin;

fn copy_action(text: &str) -> ItemAction {
    ItemAction {
        id: "copy".into(),
        label: "Copy".into(),
        shortcut_hint: "↩".into(),
        kind: ActionKind::CopyText,
        target: text.into(),
    }
}

fn to_item(hit: DevHit) -> ResultItem {
    ResultItem {
        id: hit.id,
        title: hit.title,
        subtitle: hit.subtitle,
        icon_key: "plugin".into(),
        badge: hit.badge,
        path: None,
        preview_text: hit.preview,
        autocomplete: hit.autocomplete,
        score: hit.score,
        primary_action: copy_action(&hit.copy_text),
        secondary_actions: Vec::new(),
    }
}

fn now_clock() -> (u64, u128) {
    match SystemTime::now().duration_since(UNIX_EPOCH) {
        Ok(duration) => (duration.as_secs(), duration.as_millis()),
        Err(_) => (0, 0),
    }
}

fn random_bytes() -> Result<[u8; 16], String> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).map_err(|err| format!("randomness unavailable: {err}"))?;
    Ok(bytes)
}

impl Guest for DevtoolsPlugin {
    fn info() -> PluginInfo {
        PluginInfo {
            id: "devtools".into(),
            name: "Devtools".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            description:
                "Offline developer utilities for UUID, encoding, hashes, color, time, and JSON"
                    .into(),
            default_trigger: "dev".into(),
            icon_key: "plugin".into(),
            accent_hex: "#06B6D4".into(),
            placeholder: "uuid, b64, sha256, color, ts, json".into(),
        }
    }

    fn query(input: QueryInput) -> Result<Vec<ResultItem>, String> {
        if host::is_canceled() {
            return Ok(Vec::new());
        }
        let (now_secs, now_millis) = now_clock();
        let uuid_bytes = if command_is_uuid(&input.terms) {
            match random_bytes() {
                Ok(bytes) => Some(bytes),
                Err(err) => {
                    host::log("warn", &err);
                    None
                }
            }
        } else {
            None
        };
        if host::is_canceled() {
            return Ok(Vec::new());
        }
        Ok(
            run_dev(&input.terms, now_secs, now_millis, uuid_bytes, input.limit)
                .into_iter()
                .map(to_item)
                .collect(),
        )
    }

    fn execute(action_id: String, _payload: String) -> Result<ActionOutcome, String> {
        Err(format!("unsupported action `{action_id}`"))
    }
}

export!(DevtoolsPlugin);
