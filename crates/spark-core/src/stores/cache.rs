use std::path::{Path, PathBuf};
use std::sync::Mutex;

use super::io::{FileStamp, StampProbe, lock_poison_tolerant, probe_regular_file_stamp};

const MAX_CACHE_SLOTS: usize = 16;
const MAX_CACHED_RAW_BYTES: usize = 256 * 1024;

struct CachedSlot<T> {
    path: PathBuf,
    stamp: FileStamp,
    raw_bytes: Vec<u8>,
    entries: Vec<T>,
}

/// Bounded, poison-tolerant JSON store cache eliminating per-keystroke disk reads
/// and `serde_json` reparsing while remaining coherent across instant test overwrites.
pub(super) struct StoreSnapshotCache<T> {
    slots: Mutex<Vec<CachedSlot<T>>>,
}

impl<T: Clone> StoreSnapshotCache<T> {
    pub(super) const fn new() -> Self {
        Self {
            slots: Mutex::new(Vec::new()),
        }
    }

    pub(super) fn lookup_mature(&self, path: &Path) -> Option<Vec<T>> {
        let StampProbe::Regular(stamp) = probe_regular_file_stamp(path) else {
            return None;
        };
        if !stamp.is_mature() {
            return None;
        }
        let guard = lock_poison_tolerant(&self.slots);
        guard
            .iter()
            .find(|slot| slot.path == path && slot.stamp == stamp)
            .map(|slot| slot.entries.clone())
    }

    pub(super) fn lookup_by_bytes(&self, path: &Path, bytes: &[u8]) -> Option<Vec<T>> {
        if bytes.len() > MAX_CACHED_RAW_BYTES {
            return None;
        }
        let next_stamp = match probe_regular_file_stamp(path) {
            StampProbe::Regular(stamp) => Some(stamp),
            _ => None,
        };
        let mut guard = lock_poison_tolerant(&self.slots);
        let slot = guard
            .iter_mut()
            .find(|slot| slot.path == path && slot.raw_bytes == bytes)?;
        if let Some(stamp) = next_stamp {
            slot.stamp = stamp;
        }
        Some(slot.entries.clone())
    }

    pub(super) fn put(&self, path: &Path, bytes: &[u8], entries: &[T]) {
        if bytes.len() > MAX_CACHED_RAW_BYTES {
            self.invalidate(path);
            return;
        }
        let StampProbe::Regular(stamp) = probe_regular_file_stamp(path) else {
            self.invalidate(path);
            return;
        };
        let mut guard = lock_poison_tolerant(&self.slots);
        if let Some(existing) = guard.iter_mut().find(|slot| slot.path == path) {
            existing.stamp = stamp;
            existing.raw_bytes.clear();
            existing.raw_bytes.extend_from_slice(bytes);
            existing.entries = entries.to_vec();
            return;
        }
        if guard.len() >= MAX_CACHE_SLOTS {
            guard.remove(0);
        }
        guard.push(CachedSlot {
            path: path.to_path_buf(),
            stamp,
            raw_bytes: bytes.to_vec(),
            entries: entries.to_vec(),
        });
    }

    pub(super) fn invalidate(&self, path: &Path) {
        let mut guard = lock_poison_tolerant(&self.slots);
        guard.retain(|slot| slot.path != path);
    }
}
