use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

use spark_core::notes::{NoteStats, NoteSummary};

static NEXT_CACHE_EPOCH: AtomicU64 = AtomicU64::new(1);

struct SummarySnapshot {
    config_dir: PathBuf,
    epoch: u64,
    summaries: Vec<NoteSummary>,
}

fn cache_slot() -> &'static Mutex<Option<SummarySnapshot>> {
    static CACHE: OnceLock<Mutex<Option<SummarySnapshot>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(None))
}

/// Stores a fresh `NoteSummary` snapshot for `config_dir` and returns its unique epoch token.
pub(super) fn store_cached_summaries(config_dir: PathBuf, summaries: Vec<NoteSummary>) -> u64 {
    let epoch = NEXT_CACHE_EPOCH.fetch_add(1, Ordering::Relaxed);
    let mut guard = cache_slot().lock().unwrap_or_else(|e| e.into_inner());
    *guard = Some(SummarySnapshot {
        config_dir,
        epoch,
        summaries,
    });
    epoch
}

/// Reads the cached `NoteSummary` snapshot when `epoch` matches the active `State` instance
/// and `config_dir`, avoiding full-disk re-reads on instant search and `#tag` filter clicks.
pub(super) fn read_cached_summaries(config_dir: &Path, epoch: u64) -> Option<Vec<NoteSummary>> {
    if epoch == 0 {
        return None;
    }
    let guard = cache_slot().lock().unwrap_or_else(|e| e.into_inner());
    let snap = guard.as_ref()?;
    (snap.epoch == epoch && snap.config_dir == config_dir).then(|| snap.summaries.clone())
}

/// Updates an active note's summary in the in-memory cache while typing so instant search and
/// `#tag` counts stay current even before the 300ms debounced disk write completes.
pub(super) fn patch_cached_summary(
    config_dir: &Path,
    epoch: u64,
    id: &str,
    title: &str,
    preview: &str,
    tags: Vec<String>,
    stats: NoteStats,
) -> Option<Vec<NoteSummary>> {
    if epoch == 0 {
        return None;
    }
    let mut guard = cache_slot().lock().unwrap_or_else(|e| e.into_inner());
    let snap = guard.as_mut()?;
    if snap.epoch != epoch || snap.config_dir != config_dir {
        return None;
    }
    if let Some(entry) = snap.summaries.iter_mut().find(|n| n.id == id) {
        entry.title = title.to_string();
        entry.preview = preview.to_string();
        entry.tags = tags;
        entry.stats = stats;
    }
    Some(snap.summaries.clone())
}
