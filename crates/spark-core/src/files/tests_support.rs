use std::time::{Duration, Instant};

use crate::model::{ItemAction, ItemKind, NamedAction, SearchItem};

use super::{
    CANCEL_WALK_AFTER_VISITS, SEARCH_CACHE_TTL, lock_file_search_cache, reveal_shortcut_hint,
    shorten_home_path,
};

pub(super) fn assert_path_actions(item: &SearchItem, path: &str) {
    assert_eq!(item.path.as_deref(), Some(path));
    assert_eq!(item.subtitle, shorten_home_path(path));
    assert!(matches!(
        &item.primary_action,
        ItemAction::OpenPath { path: action_path } if action_path == path
    ));
    assert!(item.secondary_actions.len() <= 5);
    assert!(
        item.secondary_actions
            .iter()
            .all(|action| !action.id.is_empty())
    );
    assert_eq!(item.secondary_actions[0].id, "reveal-in-finder");
    assert_eq!(
        item.secondary_actions[0].shortcut_hint,
        reveal_shortcut_hint()
    );
    assert_eq!(
        item.secondary_actions[0].icon_key.as_deref(),
        Some("finder")
    );
    assert!(matches!(
        &item.secondary_actions[0].action,
        ItemAction::RevealInFinder { path: action_path } if action_path == path
    ));
    assert!(
        item.secondary_actions
            .iter()
            .any(|action| action.id == "copy-path")
    );
    assert!(
        item.secondary_actions
            .iter()
            .any(|action| action.id == "copy-name")
    );
    if item.kind != ItemKind::Directory {
        return;
    }
    assert!(
        item.secondary_actions
            .iter()
            .any(|action| action.id == "open-in-terminal" || action.id == "open-in-vscode")
    );
}

pub(super) fn action_ids(actions: &[NamedAction]) -> Vec<&str> {
    actions.iter().map(|action| action.id.as_str()).collect()
}

pub(super) fn cache_test_lock() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    LOCK.lock().unwrap_or_else(|err| err.into_inner())
}

pub(super) fn backdate_search_cache() {
    let mut cache = lock_file_search_cache();
    for entry in &mut cache.entries {
        entry.stored_at = entry
            .stored_at
            .checked_sub(SEARCH_CACHE_TTL)
            .unwrap_or_else(|| Instant::now() - (SEARCH_CACHE_TTL + Duration::from_secs(1)));
    }
}

pub(super) struct CancelWalkGuard;

impl CancelWalkGuard {
    pub(super) fn after(visits: usize) -> Self {
        CANCEL_WALK_AFTER_VISITS.store(visits, std::sync::atomic::Ordering::Relaxed);
        Self
    }
}

impl Drop for CancelWalkGuard {
    fn drop(&mut self) {
        CANCEL_WALK_AFTER_VISITS.store(usize::MAX, std::sync::atomic::Ordering::Relaxed);
    }
}
