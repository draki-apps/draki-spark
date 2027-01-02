//! Windows browser tab discovery combining Chromium CDP and Firefox `mozLz40\0`.

use std::fs::OpenOptions;
use std::path::{Path, PathBuf};

use spark_plugin_sdk::browser_config::{EnabledBrowsers, firefox_profiles_dir};

use crate::catalog::{ActiveBrowserTab, BrowserEngine, BrowserSpec, BrowserTab};
use crate::cdp;
use crate::firefox_lz4::{active_tab_from_list, collect_tabs_from_profiles_dir};

const ERROR_SHARING_VIOLATION: i32 = 32;

pub(super) fn list_open_tabs(enabled: EnabledBrowsers) -> Vec<BrowserTab> {
    let want_chromium = cdp::any_chromium_enabled(enabled);
    let want_firefox = enabled.allows("firefox");
    if want_chromium && want_firefox {
        return std::thread::scope(|scope| {
            let ff = scope.spawn(list_firefox_tabs);
            let mut tabs = cdp::list_cdp_tabs(enabled);
            if let Ok(ff_tabs) = ff.join() {
                tabs.extend(ff_tabs);
            }
            tabs
        });
    }
    if want_chromium {
        return cdp::list_cdp_tabs(enabled);
    }
    if want_firefox {
        return list_firefox_tabs();
    }
    Vec::new()
}

pub(super) fn list_tabs(spec: BrowserSpec) -> Vec<BrowserTab> {
    match spec.engine {
        BrowserEngine::Chromium => cdp::list_cdp_tabs_for_spec(spec),
        BrowserEngine::Firefox => list_firefox_tabs(),
        BrowserEngine::Safari => Vec::new(),
    }
}

pub(super) fn active_tab(spec: BrowserSpec) -> Option<ActiveBrowserTab> {
    match spec.engine {
        BrowserEngine::Chromium => cdp::probe_active_tab(spec),
        BrowserEngine::Firefox => active_tab_from_list(list_firefox_tabs()),
        BrowserEngine::Safari => None,
    }
}

fn list_firefox_tabs() -> Vec<BrowserTab> {
    for root in windows_firefox_profile_roots() {
        let locked = has_locked_parent_lock(&root);
        let tabs = collect_tabs_from_profiles_dir(&root, locked);
        if !tabs.is_empty() {
            return tabs;
        }
    }
    Vec::new()
}

fn windows_firefox_profile_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Some(primary) = firefox_profiles_dir() {
        roots.push(primary);
    }
    if let Ok(appdata) = std::env::var("APPDATA") {
        let fallback = PathBuf::from(appdata).join("Mozilla/Firefox/Profiles");
        if !roots.contains(&fallback) {
            roots.push(fallback);
        }
    }
    roots
}

/// On Windows, Firefox holds an exclusive non-shared lock on `<profile>\parent.lock` while open.
fn has_locked_parent_lock(profiles_dir: &Path) -> bool {
    let Ok(entries) = std::fs::read_dir(profiles_dir) else {
        return false;
    };
    for entry in entries.flatten() {
        let lock_file = entry.path().join("parent.lock");
        if !lock_file.exists() {
            continue;
        }
        if let Err(err) = OpenOptions::new().write(true).open(&lock_file)
            && err.raw_os_error() == Some(ERROR_SHARING_VIOLATION)
        {
            return true;
        }
    }
    false
}
