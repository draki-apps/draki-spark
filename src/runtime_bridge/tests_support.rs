#![allow(unused_imports)]
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use spark_core::{
    ControlChoice, FilePreview, FrontmostAppRef, ItemAction, ItemControl, ItemKind, NamedAction,
    PluginActionOutcome, SearchItem, TriggerBadge,
};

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
use super::runtime::*;
use super::search::*;
use super::summon::*;
use super::triggers::*;
use super::types::*;
pub(in crate::runtime_bridge) fn item(
    kind: ItemKind,
    primary: ItemAction,
    secondary: Vec<NamedAction>,
    path: Option<&str>,
) -> SearchItem {
    SearchItem {
        id: "id".to_string(),
        title: "Title".to_string(),
        subtitle: "Subtitle".to_string(),
        kind,
        icon_key: kind.as_str().to_string(),
        path: path.map(str::to_string),
        preview_text: None,
        badge: None,
        autocomplete: None,
        score: 1,
        primary_action: primary,
        secondary_actions: secondary,
        control: None,
    }
}
pub(in crate::runtime_bridge) struct TestTemp {
    path: PathBuf,
}
impl TestTemp {
    pub(in crate::runtime_bridge) fn new(prefix: &str) -> Self {
        static SEQ: AtomicU64 = AtomicU64::new(0);
        let seq = SEQ.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("{prefix}-{}-{seq}", std::process::id()));
        std::fs::create_dir_all(&path).expect("temp dir");
        Self { path }
    }

    pub(in crate::runtime_bridge) fn path(&self) -> &Path {
        &self.path
    }
}
impl Drop for TestTemp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}
#[cfg(unix)]
pub(in crate::runtime_bridge) fn assert_same_dir(actual: &Path, expected: &Path) {
    let actual = std::fs::canonicalize(actual).unwrap_or_else(|_| actual.to_path_buf());
    let expected = std::fs::canonicalize(expected).unwrap_or_else(|_| expected.to_path_buf());
    assert_eq!(actual, expected);
}
pub(in crate::runtime_bridge) fn app_ref(
    pid: i32,
    bundle: Option<&str>,
    name: Option<&str>,
) -> FrontmostAppRef {
    FrontmostAppRef {
        pid: Some(pid),
        bundle_id: bundle.map(str::to_owned),
        name: name.map(str::to_owned),
    }
}
pub(in crate::runtime_bridge) fn seed_latest(
    runtime: &SparkRuntime,
    query: &str,
    items: Vec<SearchItem>,
) {
    let mut latest = lock_mutex(&runtime.latest);
    latest.generation = latest.generation.saturating_add(1);
    latest.query = query.to_string();
    latest.items = items;
}
