//! Linux (GNOME) browser tab discovery combining Chromium CDP and Firefox `mozLz40\0`.

use std::path::{Path, PathBuf};

use spark_plugin_sdk::browser_config::{EnabledBrowsers, firefox_profiles_dir};

use crate::catalog::{ActiveBrowserTab, BrowserEngine, BrowserSpec, BrowserTab};
use crate::cdp;
use crate::firefox_lz4::{active_tab_from_list, collect_tabs_from_profiles_dir};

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
    let running = is_firefox_process_running();
    for root in linux_firefox_profile_roots() {
        let allow_prev = running || has_profile_lock(&root);
        let tabs = collect_tabs_from_profiles_dir(&root, allow_prev);
        if !tabs.is_empty() {
            return tabs;
        }
    }
    Vec::new()
}

fn linux_firefox_profile_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Some(primary) = firefox_profiles_dir() {
        roots.push(primary);
    }
    if let Some(home) = std::env::var_os("HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
    {
        for extra in [
            home.join(".var/app/org.mozilla.firefox/.mozilla/firefox"),
            home.join("snap/firefox/common/.mozilla/firefox"),
        ] {
            if !roots.contains(&extra) {
                roots.push(extra);
            }
        }
    }
    roots
}

/// Pure `/proc` scan (zero subprocesses) checking for a running `firefox` binary.
fn is_firefox_process_running() -> bool {
    let Ok(entries) = std::fs::read_dir("/proc") else {
        return false;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(pid_text) = name.to_str() else {
            continue;
        };
        if !pid_text.bytes().all(|b| b.is_ascii_digit()) {
            continue;
        }
        let comm_path = entry.path().join("comm");
        let Ok(comm) = std::fs::read_to_string(comm_path) else {
            continue;
        };
        let proc_name = comm.trim().to_ascii_lowercase();
        if proc_name == "firefox"
            || proc_name == "firefox-bin"
            || proc_name == "firefox-esr"
            || proc_name.starts_with("firefox-")
        {
            return true;
        }
    }
    false
}

fn has_profile_lock(profiles_dir: &Path) -> bool {
    let Ok(entries) = std::fs::read_dir(profiles_dir) else {
        return false;
    };
    for entry in entries.flatten() {
        let dir = entry.path();
        if !dir.is_dir() {
            continue;
        }
        if let Ok(target) = std::fs::read_link(dir.join("lock"))
            && let Some(target_str) = target.to_str()
            && let Some((_, pid)) = target_str.rsplit_once(":+")
            && !pid.is_empty()
            && pid.bytes().all(|b| b.is_ascii_digit())
            && Path::new("/proc").join(pid).exists()
        {
            return true;
        }
    }
    false
}
