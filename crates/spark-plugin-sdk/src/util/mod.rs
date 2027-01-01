//! Shared query, cache, and launcher-item helpers for native Spark plugins.

use std::future::Future;
use std::pin::Pin;
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use spark_core::{PluginActionOutcome, QueryContext, SearchItem};
use tokio_util::sync::CancellationToken;

mod fs;
mod items;
mod process;
mod search;

pub use fs::{shorten_path, write_atomic};
pub use items::{
    ItemDraft, draft_item, draft_item_with_control, named, named_with_icon, truncate_chars,
};
pub use process::{
    CommandOutput, ShellCommand, blocking, command_error, find_executable, is_executable,
    run_command, spawn_detached,
};
pub use search::{Scorer, finalize, normalized_trigger, search_text, sort_items};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PluginMeta {
    pub id: &'static str,
    pub name: &'static str,
    pub description: &'static str,
    pub trigger: &'static str,
    pub icon_key: &'static str,
    pub accent_hex: &'static str,
    pub category: &'static str,
    pub placeholder: &'static str,
    pub debounce_ms: u64,
}

pub trait BuiltinPlugin: Send + Sync {
    fn meta(&self) -> &'static PluginMeta;

    fn query<'a>(
        &'a self,
        ctx: &'a QueryContext,
        cancel: &'a CancellationToken,
    ) -> Pin<Box<dyn Future<Output = Vec<SearchItem>> + Send + 'a>>;

    fn execute<'a>(
        &'a self,
        action_id: &'a str,
        payload: &'a str,
        cancel: &'a CancellationToken,
    ) -> Pin<Box<dyn Future<Output = anyhow::Result<PluginActionOutcome>> + Send + 'a>>;
}

pub fn box_future<'a, T, F>(future: F) -> Pin<Box<dyn Future<Output = T> + Send + 'a>>
where
    F: Future<Output = T> + Send + 'a,
{
    Box::pin(future)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostOs {
    Macos,
    Linux,
    Windows,
}

pub fn host_os() -> HostOs {
    if cfg!(target_os = "macos") {
        HostOs::Macos
    } else if cfg!(target_os = "windows") {
        HostOs::Windows
    } else {
        HostOs::Linux
    }
}

pub fn effective_limit(limit: usize) -> usize {
    if limit == 0 { 50 } else { limit }
}

pub fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().expect("builtin plugin mutex poisoned")
}

pub struct Cache<T> {
    ttl: Duration,
    inner: Mutex<Option<(Instant, T)>>,
}

impl<T> Cache<T> {
    pub fn new(ttl: Duration) -> Self {
        Self {
            ttl,
            inner: Mutex::new(None),
        }
    }

    pub fn clear(&self) {
        *lock(&self.inner) = None;
    }
}

impl<T: Clone> Cache<T> {
    pub fn get(&self) -> Option<T> {
        let guard = lock(&self.inner);
        let (stored, value) = guard.as_ref()?;
        if stored.elapsed() < self.ttl {
            Some(value.clone())
        } else {
            None
        }
    }

    pub fn set(&self, value: T) {
        *lock(&self.inner) = Some((Instant::now(), value));
    }
}

pub fn outcome(toast: impl Into<String>, close: bool) -> PluginActionOutcome {
    PluginActionOutcome {
        close_launcher: close,
        toast: Some(toast.into()),
        ..PluginActionOutcome::default()
    }
}
