//! Global single-letter marks (`marks.nvim` / Harpoon style) host bridge.

use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

#[cfg(not(test))]
use anyhow::Context;
use spark_core::{MarkEntry, MarkKind, MarkStore};

use super::browse::{directory_browse_query, expand_browse_path};
use super::catalog::{emit_host_config_changed, spark_config_dir};
use super::launcher::hide_launcher;
#[cfg(not(test))]
use super::launcher::install;
pub use super::marks_infer::{
    MarkSource, display_mark_label, display_mark_target, infer_mark_candidate, mark_kind_label,
    marks_snapshot_items,
};
pub(in crate::runtime_bridge) use super::marks_infer::{
    marks_result_items, parse_mark_slot_item_id, parse_slot_str,
};
use super::runtime::SparkRuntime;
use super::triggers::lock_mutex;
use super::types::ActionFeedback;

pub const MARKS_PLUGIN_ID: &str = "spark-marks";
pub const MAX_STACKED_MARK_CHIPS: usize = 5;

static MARKS_IO_LOCK: Mutex<()> = Mutex::new(());

#[cfg(test)]
static MARK_OPEN_LOG: Mutex<Vec<(MarkKind, String)>> = Mutex::new(Vec::new());

/// Outcome of jumping to a pinned mark.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MarkJumpResult {
    /// Directory mark: keep Spark open and immediately browse this directory query.
    BrowseDir(String),
    /// File, App, or URL mark opened externally.
    Opened { toast: String },
    /// Mark activation failed.
    Failed(String),
}

pub(in crate::runtime_bridge) struct MarksQuery<'a> {
    pub(in crate::runtime_bridge) keyword: &'a str,
    pub(in crate::runtime_bridge) filter: &'a str,
}

/// Parses `mk`, `mk <filter>`, `'`, or `'<filter>` queries.
pub(in crate::runtime_bridge) fn parse_marks_query(query: &str) -> Option<MarksQuery<'_>> {
    let trimmed = query.trim_start();
    if trimmed.is_empty() {
        return None;
    }
    if let Some(rest) = trimmed.strip_prefix('\'') {
        return Some(MarksQuery {
            keyword: "'",
            filter: rest.trim(),
        });
    }
    let (head, rest) = trimmed
        .split_once(char::is_whitespace)
        .unwrap_or((trimmed, ""));
    if head.eq_ignore_ascii_case("mk") {
        return Some(MarksQuery {
            keyword: head,
            filter: rest.trim(),
        });
    }
    None
}

fn load_store() -> MarkStore {
    #[cfg(test)]
    super::isolate_test_runtime_dirs();
    MarkStore::load(&spark_config_dir())
}

/// Lists all persisted marks sorted deterministically by slot (`'a'..'z'`).
pub fn list_marks() -> Vec<MarkEntry> {
    let _guard = lock_mutex(&MARKS_IO_LOCK);
    load_store().list()
}

/// Looks up one mark by slot (case-insensitive).
pub fn get_mark(slot: char) -> Option<MarkEntry> {
    let _guard = lock_mutex(&MARKS_IO_LOCK);
    load_store().get(slot).cloned()
}

/// Finds the lowest slot already pinned to `target`.
pub fn find_mark_slot(target: &str) -> Option<char> {
    let _guard = lock_mutex(&MARKS_IO_LOCK);
    load_store().find_slot(target)
}

/// Returns up to `max` marks in deterministic ascending slot order for query-bar chips.
pub fn stacked_mark_chips(max: usize) -> Vec<MarkEntry> {
    let _guard = lock_mutex(&MARKS_IO_LOCK);
    load_store().stacked_chips(max)
}

/// Saves or overwrites a mark on `slot` and notifies Launcher & Settings to refresh.
pub fn save_mark(
    slot: char,
    label: String,
    kind: MarkKind,
    target: String,
    icon_key: String,
) -> anyhow::Result<MarkEntry> {
    let saved = {
        let _guard = lock_mutex(&MARKS_IO_LOCK);
        let dir = {
            #[cfg(test)]
            super::isolate_test_runtime_dirs();
            spark_config_dir()
        };
        let mut store = MarkStore::load(&dir);
        let saved = store.set(MarkEntry {
            slot,
            label,
            kind,
            target,
            icon_key,
            pinned_at_ms: now_ms(),
        })?;
        store.save(&dir)?;
        saved
    };
    emit_host_config_changed();
    Ok(saved)
}

/// Removes a mark from `slot` and notifies Launcher & Settings to refresh.
pub fn remove_mark(slot: char) -> anyhow::Result<bool> {
    let removed = {
        let _guard = lock_mutex(&MARKS_IO_LOCK);
        let dir = {
            #[cfg(test)]
            super::isolate_test_runtime_dirs();
            spark_config_dir()
        };
        let mut store = MarkStore::load(&dir);
        let existed = store.remove(slot).is_some();
        if existed {
            store.save(&dir)?;
        }
        existed
    };
    if removed {
        emit_host_config_changed();
    }
    Ok(removed)
}

/// Ensures `marks.json` exists and opens it with the OS default handler.
pub fn open_marks_file() -> anyhow::Result<()> {
    let path = {
        let _guard = lock_mutex(&MARKS_IO_LOCK);
        let dir = {
            #[cfg(test)]
            super::isolate_test_runtime_dirs();
            spark_config_dir()
        };
        let path = MarkStore::file_path(&dir);
        if !path.is_file() {
            let store = MarkStore::load(&dir);
            store.save(&dir)?;
        }
        path
    };
    let target = path.to_string_lossy().into_owned();
    #[cfg(test)]
    {
        lock_mutex(&MARK_OPEN_LOG).push((MarkKind::File, target));
        Ok(())
    }
    #[cfg(not(test))]
    {
        if spark_core::bdd_fixture::active().is_some() {
            return Ok(());
        }
        install().open_path(&target)
    }
}

/// Executes a mark jump according to its [`MarkKind`].
pub fn activate_mark(entry: &MarkEntry) -> MarkJumpResult {
    let label = display_mark_label(entry);
    match entry.kind {
        MarkKind::Dir => {
            let expanded = expand_browse_path(&entry.target);
            MarkJumpResult::BrowseDir(directory_browse_query(&expanded))
        }
        MarkKind::File | MarkKind::App => {
            let expanded = expand_browse_path(&entry.target);
            let target = expanded.to_string_lossy().into_owned();
            match open_mark_path(entry.kind, &target) {
                Ok(()) => MarkJumpResult::Opened {
                    toast: format!("Opened '{} · {label}", entry.slot),
                },
                Err(err) => {
                    MarkJumpResult::Failed(format!("Could not open '{}: {err}", entry.slot))
                }
            }
        }
        MarkKind::Url => match open_mark_url(&entry.target) {
            Ok(()) => MarkJumpResult::Opened {
                toast: format!("Opened '{} · {label}", entry.slot),
            },
            Err(err) => MarkJumpResult::Failed(format!("Could not open '{}: {err}", entry.slot)),
        },
    }
}

impl SparkRuntime {
    pub(in crate::runtime_bridge) async fn execute_marks_action(
        &self,
        query: &str,
        action_id: &str,
        payload: &str,
    ) -> ActionFeedback {
        match action_id {
            "empty" => ActionFeedback::toast("No marks pinned yet"),
            "no_match" => ActionFeedback::toast("No marks match"),
            "jump" => {
                let Some(slot) = parse_slot_str(payload) else {
                    return ActionFeedback::toast("Invalid mark slot");
                };
                let Some(entry) = get_mark(slot) else {
                    return ActionFeedback::toast(format!("No mark set on '{slot}"));
                };
                match activate_mark(&entry) {
                    MarkJumpResult::BrowseDir(browse_query) => {
                        self.complete_query(browse_query).await
                    }
                    MarkJumpResult::Opened { toast } => ActionFeedback::toast(toast),
                    MarkJumpResult::Failed(err) => ActionFeedback::toast(err),
                }
            }
            "remove" => {
                let Some(slot) = parse_slot_str(payload) else {
                    return ActionFeedback::toast("Invalid mark slot");
                };
                match remove_mark(slot) {
                    Ok(true) => {
                        let toast = format!("Removed mark '{slot}");
                        if parse_marks_query(query).is_some() {
                            let generation = self.begin_search();
                            let search = self.finish_marks_search(generation, query);
                            ActionFeedback::refreshed(toast, search)
                        } else {
                            ActionFeedback::toast(toast)
                        }
                    }
                    Ok(false) => ActionFeedback::toast(format!("No mark set on '{slot}")),
                    Err(err) => ActionFeedback::toast(format!("Could not remove mark: {err}")),
                }
            }
            _ => ActionFeedback::toast(String::new()),
        }
    }
}

fn open_mark_path(kind: MarkKind, target: &str) -> anyhow::Result<()> {
    #[cfg(test)]
    {
        lock_mutex(&MARK_OPEN_LOG).push((kind, target.to_string()));
        hide_launcher();
        Ok(())
    }
    #[cfg(not(test))]
    {
        let _ = kind;
        if spark_core::bdd_fixture::active().is_some() {
            hide_launcher();
            return Ok(());
        }
        install()
            .open_path(target)
            .with_context(|| format!("open path `{target}`"))?;
        hide_launcher();
        Ok(())
    }
}

fn open_mark_url(url: &str) -> anyhow::Result<()> {
    #[cfg(test)]
    {
        lock_mutex(&MARK_OPEN_LOG).push((MarkKind::Url, url.to_string()));
        hide_launcher();
        Ok(())
    }
    #[cfg(not(test))]
    {
        if let Some(fixture) = spark_core::bdd_fixture::active() {
            fixture.record_action(spark_core::bdd_fixture::RecordedAction::OpenUrl {
                url: url.to_string(),
            });
            hide_launcher();
            return Ok(());
        }
        install()
            .open_url(url)
            .with_context(|| format!("open url `{url}`"))?;
        hide_launcher();
        Ok(())
    }
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|dur| dur.as_millis() as u64)
        .unwrap_or(0)
}

#[cfg(test)]
pub(crate) struct ClearMarksGuard;

#[cfg(test)]
impl ClearMarksGuard {
    pub(crate) fn new() -> Self {
        clear_marks_for_test();
        Self
    }
}

#[cfg(test)]
impl Drop for ClearMarksGuard {
    fn drop(&mut self) {
        clear_marks_for_test();
    }
}

#[cfg(test)]
pub(crate) fn clear_marks_for_test() {
    let _guard = lock_mutex(&MARKS_IO_LOCK);
    super::isolate_test_runtime_dirs();
    let path = MarkStore::file_path(&spark_config_dir());
    let _ = std::fs::remove_file(path);
    lock_mutex(&MARK_OPEN_LOG).clear();
}

#[cfg(test)]
pub(crate) fn take_mark_open_log() -> Vec<(MarkKind, String)> {
    std::mem::take(&mut *lock_mutex(&MARK_OPEN_LOG))
}
