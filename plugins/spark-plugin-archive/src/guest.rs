//! Guest entry for archive compression and extraction.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;

use spark_plugin_guest::{
    ActionOutcome, HostApi, PluginInfo, QueryInput, ResultItem, SparkGuestPlugin, WasmHost,
    outcome_toast,
};

use super::exec::run_job;
use super::plan::{JobPayload, contains_archive_keyword, items_for, parse_archive_args};

struct ArchivePlugin;

const MAX_RETAINED_SECRETS: u64 = 32;

struct Secrets {
    values: HashMap<String, String>,
    next: u64,
}

fn secrets() -> &'static Mutex<Secrets> {
    static SECRETS: std::sync::OnceLock<Mutex<Secrets>> = std::sync::OnceLock::new();
    SECRETS.get_or_init(|| {
        Mutex::new(Secrets {
            values: HashMap::new(),
            next: 0,
        })
    })
}

fn remember_secret(password: &str) -> String {
    let mut secrets = secrets().lock().unwrap_or_else(|err| err.into_inner());
    secrets.next = secrets.next.saturating_add(1);
    let id = format!("pw-{}", secrets.next);
    if let Some(evict) = secrets.next.checked_sub(MAX_RETAINED_SECRETS)
        && evict > 0
    {
        secrets.values.remove(&format!("pw-{evict}"));
    }
    secrets.values.insert(id.clone(), password.to_owned());
    id
}

fn take_secret(id: Option<&str>) -> Result<Option<String>, String> {
    let Some(id) = id.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(None);
    };
    secrets()
        .lock()
        .unwrap_or_else(|err| err.into_inner())
        .values
        .get(id)
        .cloned()
        .map(Some)
        .ok_or_else(|| "password expired, run the search again".to_owned())
}

pub fn query_with(host: &impl HostApi, input: &QueryInput) -> Result<Vec<ResultItem>, String> {
    if host.is_canceled() {
        return Ok(Vec::new());
    }
    let trigger = input.trigger.as_deref().map(str::trim).unwrap_or("");
    let triggered = trigger.eq_ignore_ascii_case("zip");
    if !trigger.is_empty() && !triggered {
        return Ok(Vec::new());
    }
    let text = input.terms.trim();
    let context = host.get_context().ok();
    let home = context
        .as_ref()
        .and_then(|ctx| ctx.home_dir.as_deref())
        .unwrap_or("");
    let selected = context
        .as_ref()
        .map(|ctx| ctx.selected_files.clone())
        .unwrap_or_default();
    let parsed = parse_archive_args(text);
    let global_match =
        (contains_archive_keyword(text) && !selected.is_empty()) || !parsed.paths.is_empty();
    if !triggered && !global_match {
        return Ok(Vec::new());
    }
    let targets = if parsed.paths.is_empty() {
        selected
            .into_iter()
            .map(|p| expand_tilde_path(&p, home))
            .collect::<Vec<_>>()
    } else {
        parsed
            .paths
            .iter()
            .map(|p| expand_tilde_path(&p.display().to_string(), home))
            .collect::<Vec<_>>()
    };
    if targets.is_empty() {
        return Ok(vec![super::plan::hint(
            "archive-compress:hint:empty",
            "Select files or provide a path",
            "Try zip ~/Documents/report, or select items and type zip",
        )]);
    }
    let secret_id = parsed
        .password
        .as_deref()
        .filter(|value| !value.is_empty())
        .map(remember_secret);
    let mut items = items_for(&parsed, &targets, secret_id, |path| {
        host.fs_stat(&path.display().to_string())
            .is_ok_and(|stat| stat.exists)
    });
    let limit = usize::try_from(input.limit).unwrap_or(usize::MAX);
    if limit > 0 && items.len() > limit {
        items.truncate(limit);
    }
    Ok(items)
}

fn expand_tilde_path(raw: &str, home: &str) -> PathBuf {
    let trimmed_home = home.trim_end_matches(['/', '\\']);
    if trimmed_home.is_empty() {
        return PathBuf::from(raw);
    }
    if raw == "~" {
        return PathBuf::from(trimmed_home);
    }
    if let Some(rest) = raw.strip_prefix("~/").or_else(|| raw.strip_prefix("~\\")) {
        let sep = if trimmed_home.contains('\\') && !trimmed_home.contains('/') {
            '\\'
        } else {
            '/'
        };
        return PathBuf::from(format!("{trimmed_home}{sep}{rest}"));
    }
    PathBuf::from(raw)
}

pub fn execute_with(
    host: &impl HostApi,
    action_id: &str,
    payload: &str,
) -> Result<ActionOutcome, String> {
    if host.is_canceled() {
        return Err("cancelled".into());
    }
    if action_id == "hint" {
        return Ok(outcome_toast("Type a password after -p. It stays masked."));
    }
    let job: JobPayload =
        serde_json::from_str(payload).map_err(|_| "invalid archive action payload".to_owned())?;
    if job.op != action_id {
        return Err(format!("unsupported archive action `{action_id}`"));
    }
    let secret = take_secret(job.secret_id.as_deref())?;
    let toast = run_job(host, &job, secret.as_deref())?;
    if toast.contains("••••••")
        || secret
            .as_deref()
            .is_some_and(|secret| toast.contains(secret))
    {
        return Err("refusing to show a password".into());
    }
    let mut outcome = outcome_toast(toast);
    outcome.close_launcher = true;
    Ok(outcome)
}

impl SparkGuestPlugin for ArchivePlugin {
    fn info() -> PluginInfo {
        PluginInfo {
            id: "archive-compress".into(),
            name: "Archive & Compress".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            description: "Zip files and folders, optionally encrypted, or extract a .zip".into(),
            default_trigger: "zip".into(),
            icon_key: "archive".into(),
            accent_hex: "#F59E0B".into(),
            placeholder: "Compress the selection, or zip -p <password> [name] [path]".into(),
        }
    }

    fn query(input: QueryInput) -> Result<Vec<ResultItem>, String> {
        query_with(&WasmHost, &input)
    }

    fn execute(action_id: String, payload: String) -> Result<ActionOutcome, String> {
        execute_with(&WasmHost, &action_id, &payload)
    }
}

spark_plugin_guest::export_spark_plugin!(ArchivePlugin);
