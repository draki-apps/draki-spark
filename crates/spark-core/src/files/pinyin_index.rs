use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Instant;

use tokio_util::sync::CancellationToken;

use crate::model::SearchItem;
use crate::pinyin::{MatchClass, MatchMode};

use super::{
    PINYIN_FULL_LIMIT, PINYIN_HOME_DEPTH, PINYIN_HOT_DEPTH, PINYIN_HOT_LIMIT, PINYIN_INDEX_TTL,
    ScoredName, VisitedDirs, score_scored, sort_scored,
};

pub(super) fn is_pinyin_index_query(query: &str) -> bool {
    let query = query.trim();
    query.len() >= 2 && query.bytes().all(|byte| byte.is_ascii_alphabetic())
}

pub(super) fn pinyin_index_hits(
    root: &Path,
    query: &str,
    limit: usize,
    cancel: &CancellationToken,
) -> Vec<SearchItem> {
    if limit == 0 || cancel.is_cancelled() || !is_pinyin_index_query(query) {
        return Vec::new();
    }
    let Some(snapshot) = snapshot_for(root, cancel) else {
        return Vec::new();
    };
    if cancel.is_cancelled() {
        return Vec::new();
    }
    hits_from_snapshot(&snapshot, query, limit, cancel)
}

pub(super) fn snapshot_for(root: &Path, cancel: &CancellationToken) -> Option<Arc<PinyinSnapshot>> {
    let cached = {
        let state = lock_pinyin_index();
        state.snapshot.as_ref().and_then(|snapshot| {
            (snapshot.root == root).then(|| (Arc::clone(snapshot), snapshot.fresh()))
        })
    };
    if let Some((snapshot, fresh)) = cached {
        if !fresh {
            kick_pinyin_refresh(root.to_path_buf());
        }
        return Some(snapshot);
    }
    if cancel.is_cancelled() {
        return None;
    }
    let hot = Arc::new(build_snapshot(root, ScanKind::Hot, cancel)?);
    install_snapshot(Arc::clone(&hot), true);
    kick_pinyin_refresh(root.to_path_buf());
    Some(hot)
}

pub(super) fn hits_from_snapshot(
    snapshot: &PinyinSnapshot,
    query: &str,
    limit: usize,
    cancel: &CancellationToken,
) -> Vec<SearchItem> {
    let mut found = Vec::new();
    for (index, entry) in snapshot.entries.iter().enumerate() {
        if index % 32 == 0 && cancel.is_cancelled() {
            return Vec::new();
        }
        let Some(class) = crate::pinyin::match_name(&entry.name, query, MatchMode::Search) else {
            continue;
        };
        if class == MatchClass::LiteralSubstring {
            continue;
        }
        found.push(ScoredName {
            class,
            name: entry.name.clone(),
            path: entry.path.clone(),
            is_dir: entry.is_dir,
        });
    }
    if cancel.is_cancelled() {
        return Vec::new();
    }
    sort_scored(&mut found);
    if found.len() > limit {
        found.truncate(limit);
    }
    found.retain(|item| item.path.exists());
    score_scored(found)
}

pub(super) enum ScanKind {
    Hot,
    Full,
}

pub(super) struct IndexedName {
    pub(super) name: String,
    pub(super) path: PathBuf,
    pub(super) is_dir: bool,
}

pub(super) struct PinyinSnapshot {
    pub(super) root: PathBuf,
    pub(super) built_at: Instant,
    pub(super) entries: Vec<IndexedName>,
}

impl PinyinSnapshot {
    pub(super) fn fresh(&self) -> bool {
        Instant::now().saturating_duration_since(self.built_at) < PINYIN_INDEX_TTL
    }
}

pub(super) struct PinyinIndex {
    pub(super) snapshot: Option<Arc<PinyinSnapshot>>,
    pub(super) refreshing: bool,
}

pub(super) fn pinyin_index() -> &'static Mutex<PinyinIndex> {
    static INDEX: OnceLock<Mutex<PinyinIndex>> = OnceLock::new();
    INDEX.get_or_init(|| {
        Mutex::new(PinyinIndex {
            snapshot: None,
            refreshing: false,
        })
    })
}

pub(super) fn lock_pinyin_index() -> std::sync::MutexGuard<'static, PinyinIndex> {
    pinyin_index().lock().unwrap_or_else(|err| err.into_inner())
}

pub(super) fn install_snapshot(snapshot: Arc<PinyinSnapshot>, replace_other_roots: bool) {
    let mut state = lock_pinyin_index();
    let replace = match &state.snapshot {
        None => true,
        Some(existing) => existing.root == snapshot.root || replace_other_roots,
    };
    if !replace {
        return;
    }
    state.snapshot = Some(snapshot);
}

pub(super) fn kick_pinyin_refresh(root: PathBuf) {
    {
        let mut state = lock_pinyin_index();
        if state.refreshing {
            return;
        }
        state.refreshing = true;
    }
    let spawned = std::thread::Builder::new()
        .name("spark-pinyin-index".to_string())
        .spawn(move || {
            let built = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                build_snapshot(&root, ScanKind::Full, &CancellationToken::new())
            }));
            let mut state = lock_pinyin_index();
            if let Ok(Some(snapshot)) = built {
                let snapshot = Arc::new(snapshot);
                let replace = match &state.snapshot {
                    None => true,
                    Some(existing) => existing.root == snapshot.root,
                };
                if replace {
                    state.snapshot = Some(snapshot);
                }
            }
            state.refreshing = false;
        });
    if spawned.is_ok() {
        return;
    }
    lock_pinyin_index().refreshing = false;
}

pub(super) fn build_snapshot(
    root: &Path,
    kind: ScanKind,
    cancel: &CancellationToken,
) -> Option<PinyinSnapshot> {
    if cancel.is_cancelled() {
        return None;
    }
    let mut entries = Vec::new();
    let mut visited_dirs = VisitedDirs::default();
    let cancelled = match kind {
        ScanKind::Hot => scan_common(root, &mut entries, &mut visited_dirs, cancel),
        ScanKind::Full => scan_home(root, &mut entries, &mut visited_dirs, cancel),
    };
    if cancelled || cancel.is_cancelled() {
        return None;
    }
    Some(PinyinSnapshot {
        root: root.to_path_buf(),
        built_at: Instant::now(),
        entries,
    })
}

pub(super) fn scan_common(
    root: &Path,
    entries: &mut Vec<IndexedName>,
    visited_dirs: &mut VisitedDirs,
    cancel: &CancellationToken,
) -> bool {
    let _ = visited_dirs.enter(root);
    for name in ["Desktop", "Documents", "Downloads"] {
        if scan(
            &root.join(name),
            1,
            PINYIN_HOT_DEPTH,
            PINYIN_HOT_LIMIT,
            entries,
            visited_dirs,
            cancel,
        ) {
            return true;
        }
    }
    false
}

pub(super) fn scan_home(
    root: &Path,
    entries: &mut Vec<IndexedName>,
    visited_dirs: &mut VisitedDirs,
    cancel: &CancellationToken,
) -> bool {
    if !visited_dirs.enter(root) {
        return false;
    }
    let Ok(read) = std::fs::read_dir(root) else {
        return false;
    };
    for entry in read.flatten() {
        if entries.len() >= PINYIN_FULL_LIMIT {
            return false;
        }
        if cancel.is_cancelled() {
            return true;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        if name == "." || name == ".." || index_excluded(&name) {
            continue;
        }
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        let path = entry.path();
        let is_dir = file_type.is_dir();
        let common = is_common_dir(&name);
        entries.push(IndexedName {
            name,
            path: path.clone(),
            is_dir,
        });
        if is_dir && !file_type.is_symlink() {
            let max_depth = if common {
                PINYIN_HOT_DEPTH
            } else {
                PINYIN_HOME_DEPTH
            };
            if scan(
                &path,
                1,
                max_depth,
                PINYIN_FULL_LIMIT,
                entries,
                visited_dirs,
                cancel,
            ) {
                return true;
            }
        }
    }
    false
}

pub(super) fn scan(
    dir: &Path,
    level: u8,
    max_level: u8,
    cap: usize,
    entries: &mut Vec<IndexedName>,
    visited_dirs: &mut VisitedDirs,
    cancel: &CancellationToken,
) -> bool {
    if level > max_level {
        return false;
    }
    if cancel.is_cancelled() {
        return true;
    }
    if !visited_dirs.enter(dir) {
        return false;
    }
    let Ok(read) = std::fs::read_dir(dir) else {
        return false;
    };
    for entry in read.flatten() {
        if entries.len() >= cap {
            return false;
        }
        if cancel.is_cancelled() {
            return true;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        if name == "." || name == ".." || index_excluded(&name) {
            continue;
        }
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        let path = entry.path();
        let is_dir = file_type.is_dir();
        entries.push(IndexedName {
            name,
            path: path.clone(),
            is_dir,
        });
        if is_dir
            && !file_type.is_symlink()
            && level < max_level
            && scan(
                &path,
                level + 1,
                max_level,
                cap,
                entries,
                visited_dirs,
                cancel,
            )
        {
            return true;
        }
    }
    false
}

pub(super) fn is_common_dir(name: &str) -> bool {
    matches!(name, "Desktop" | "Documents" | "Downloads")
}

pub(super) fn index_excluded(name: &str) -> bool {
    name.starts_with('.')
        || name.eq_ignore_ascii_case("library")
        || name.eq_ignore_ascii_case("node_modules")
        || name.eq_ignore_ascii_case("target")
        || name.eq_ignore_ascii_case("applications")
}
