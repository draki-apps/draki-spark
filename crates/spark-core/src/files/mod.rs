//! Live directory browse and cancellable filename search.
//!
//! Filename search (`mdfind` or a bounded walk) keeps a short-lived, memory-bounded
//! LRU+TTL cache. Directory browsing stays uncached so creates and deletes show up
//! immediately.

#[cfg(test)]
use std::path::PathBuf;
use std::time::Duration;
#[cfg(test)]
use std::time::Instant;

#[cfg(test)]
use tokio_util::sync::CancellationToken;

#[cfg(test)]
use crate::model::{ItemAction, ItemKind, TriggerKind};
#[cfg(test)]
use crate::pinyin::MatchClass;

mod actions;
mod browse;
mod cache;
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
mod tests_hardening;
#[cfg(test)]
mod tests_support;
mod walk;

pub use language::detect_language;
pub use search::{
    browse_path, browse_path_with_pin, clear_search_cache, equivalent_paths, is_path_browse_query,
    is_windows_drive_path, is_windows_unc_path, search_files, shorten_home_path,
};
pub use spark_preview::{
    FilePreview, PreviewDirEntry, preview_path, preview_path_async, preview_path_page,
    preview_path_page_async,
};

use actions::*;
use browse::*;
use cache::*;
use pinyin_index::*;
use rank::*;
use search::*;
use walk::*;

const MAX_WALK_DEPTH: u8 = 6;
const MAX_WALK_VISITS: usize = 8_000;
const MAX_BROWSE_ENTRIES: usize = 16_384;
const SEARCH_CACHE_TTL: Duration = Duration::from_secs(25);
const SEARCH_CACHE_CAPACITY: usize = 64;
const SEARCH_CACHE_MAX_BYTES: usize = 4 * 1024 * 1024;
const PINYIN_INDEX_TTL: Duration = Duration::from_secs(60);
const PINYIN_HOT_LIMIT: usize = 4_000;
const PINYIN_FULL_LIMIT: usize = 20_000;
const PINYIN_HOT_DEPTH: u8 = 4;
const PINYIN_HOME_DEPTH: u8 = 2;

#[cfg(test)]
static CANCEL_WALK_AFTER_VISITS: std::sync::atomic::AtomicUsize =
    std::sync::atomic::AtomicUsize::new(usize::MAX);
