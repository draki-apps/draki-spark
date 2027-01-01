//! Live directory browse and cancellable filename search.
//!
//! Filename search (`mdfind` or a bounded walk) keeps a short-lived in-memory cache.
//! Directory browsing stays uncached so creates and deletes show up immediately.

#![allow(unused_imports)]
#[allow(unused_imports)]
use std::collections::VecDeque;

use std::future::poll_fn;

use std::io::Read;

use std::path::{Component, Path, PathBuf};

use std::pin::Pin;

use std::sync::{Arc, Mutex, OnceLock};

use std::task::Poll;

use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use tokio::io::{AsyncRead, ReadBuf};

use tokio_util::sync::CancellationToken;

use crate::model::{ItemAction, ItemKind, NamedAction, SearchItem, TriggerBadge, TriggerKind};

use crate::pinyin::{MatchClass, MatchMode};

mod actions;
mod browse;
mod language;
mod pinyin_index;
mod rank;
mod search;
#[cfg(test)]
mod tests_1;
#[cfg(test)]
mod tests_2;
#[cfg(test)]
mod tests_3;
#[cfg(test)]
mod tests_support;
mod walk;

pub(crate) use actions::path_actions_with_editors;
pub use language::detect_language;
pub use search::browse_path;
pub use search::browse_path_with_pin;
pub use search::clear_search_cache;
pub use search::equivalent_paths;
pub use search::is_path_browse_query;
pub use search::is_windows_drive_path;
pub use search::search_files;
pub use search::shorten_home_path;
pub use spark_preview::{
    FilePreview, PreviewDirEntry, preview_path, preview_path_async, preview_path_page,
    preview_path_page_async,
};

use actions::*;
use browse::*;
#[allow(unused_imports)]
use language::*;
use pinyin_index::*;
use rank::*;
use search::*;
use walk::*;

const MAX_WALK_DEPTH: u8 = 6;
const MAX_WALK_VISITS: usize = 8_000;
const SEARCH_CACHE_TTL: Duration = Duration::from_secs(25);
const SEARCH_CACHE_CAPACITY: usize = 64;
const PINYIN_INDEX_TTL: Duration = Duration::from_secs(60);
const PINYIN_HOT_LIMIT: usize = 4_000;
const PINYIN_FULL_LIMIT: usize = 20_000;
const PINYIN_HOT_DEPTH: u8 = 4;
const PINYIN_HOME_DEPTH: u8 = 2;

#[cfg(test)]
static CANCEL_WALK_AFTER_VISITS: std::sync::atomic::AtomicUsize =
    std::sync::atomic::AtomicUsize::new(usize::MAX);
