use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};
use spark_plugin_sdk::macos_ax::{AxApp, AxWindow};

use crate::sanitize::{
    MAX_AX_APP_NAME_CHARS, MAX_AX_BUNDLE_ID_CHARS, MAX_AX_TITLE_CHARS, MAX_CANDIDATE_APPS,
    MAX_LISTED_WINDOWS, sanitize_ax_text,
};
use crate::types::CgRecord;

const SYSTEM_CHROME: &[&str] = &[
    "Window Server",
    "Dock",
    "SystemUIServer",
    "Control Center",
    "Notification Center",
    "Spotlight",
    "Wallpaper",
    "loginwindow",
    "ScreenSaverEngine",
    "TextInputMenuAgent",
    "Universal Control",
    "WindowManager",
    "CursorUIViewService",
    "ViewBridgeAuxiliary",
    "AccessibilityUIServer",
];

/// One focusable window row for the plugin host.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WindowInfo {
    pub app_name: String,
    pub title: String,
    pub pid: i32,
    pub bundle_id: String,
    pub window_id: u32,
    pub ax_index: usize,
    pub minimized: bool,
}

#[cfg_attr(not(any(target_os = "macos", test)), allow(dead_code))]
pub(crate) fn candidate_apps(
    cg: &[CgRecord],
    self_pid: u32,
    self_names: &[&str],
) -> Vec<(i32, String)> {
    let mut seen = HashSet::new();
    let mut apps = Vec::new();
    for window in cg {
        if apps.len() >= MAX_CANDIDATE_APPS {
            break;
        }
        if !cg_window_is_candidate(window, self_pid, self_names) {
            continue;
        }
        if seen.insert(window.pid) {
            apps.push((
                window.pid,
                sanitize_ax_text(&window.owner, MAX_AX_APP_NAME_CHARS),
            ));
        }
    }
    apps
}

#[cfg_attr(not(any(target_os = "macos", test)), allow(dead_code))]
pub(crate) fn assemble(
    cg: &[CgRecord],
    ax_apps: &[AxApp],
    bundles: &HashMap<i32, String>,
    self_pid: u32,
    self_names: &[&str],
) -> Vec<WindowInfo> {
    let mut rows = Vec::new();
    for (pid, cg_name) in candidate_apps(cg, self_pid, self_names) {
        if rows.len() >= MAX_LISTED_WINDOWS {
            break;
        }
        let bundle_id = bundles
            .get(&pid)
            .map(|b| sanitize_ax_text(b, MAX_AX_BUNDLE_ID_CHARS))
            .unwrap_or_default();
        if let Some(app) = ax_apps.iter().find(|app| app.pid == pid)
            && !app.windows.is_empty()
        {
            let app_name = preferred_name(&app.app_name, &cg_name);
            if is_system_chrome(&app_name) || is_own_process(pid, &app_name, self_pid, self_names) {
                continue;
            }
            let mut used = HashSet::new();
            for (index, window) in app.windows.iter().enumerate() {
                if rows.len() >= MAX_LISTED_WINDOWS {
                    break;
                }
                if !ax_window_listed(window) {
                    continue;
                }
                let clean_title = sanitize_ax_text(&window.title, MAX_AX_TITLE_CHARS);
                if is_decoration_title(&clean_title) {
                    continue;
                }
                rows.push(WindowInfo {
                    app_name: app_name.clone(),
                    title: clean_title,
                    pid,
                    bundle_id: bundle_id.clone(),
                    window_id: take_window_id(cg, &mut used, pid, window.title.trim()),
                    ax_index: index,
                    minimized: window.minimized,
                });
            }
            continue;
        }
        push_cg_fallback(&mut rows, cg, pid, &cg_name, &bundle_id);
    }
    rows
}

#[cfg_attr(not(any(target_os = "macos", test)), allow(dead_code))]
pub(crate) fn resolve_focus(
    windows: &[WindowInfo],
    pid: i32,
    title_hint: &str,
    window_id: u32,
) -> Option<(usize, String)> {
    let rows: Vec<&WindowInfo> = windows.iter().filter(|window| window.pid == pid).collect();
    if rows.is_empty() {
        return None;
    }
    if window_id != 0
        && let Some(row) = rows.iter().find(|row| row.window_id == window_id)
    {
        return Some((row.ax_index, prefer_title(title_hint, &row.title)));
    }
    let wanted = title_hint.trim();
    if !wanted.is_empty()
        && let Some(row) = rows.iter().find(|row| row.title.trim() == wanted)
    {
        return Some((row.ax_index, row.title.clone()));
    }
    rows.iter()
        .find(|row| row.ax_index == usize::try_from(window_id).unwrap_or(usize::MAX))
        .map(|row| (row.ax_index, prefer_title(title_hint, &row.title)))
}

/// Case-insensitive rank across ASCII and Unicode. Empty query preserves original Z-order.
pub fn rank_windows(windows: &[WindowInfo], query: &str) -> Vec<WindowInfo> {
    let needle = sanitize_ax_text(query, MAX_AX_TITLE_CHARS);
    if needle.is_empty() {
        return windows.to_vec();
    }
    let needle_lower = (!needle.is_ascii()).then(|| needle.to_lowercase());
    let mut scored: Vec<(i64, usize)> = windows
        .iter()
        .enumerate()
        .filter_map(|(index, window)| {
            score_window(window, &needle, needle_lower.as_deref()).map(|score| (score, index))
        })
        .collect();
    scored.sort_unstable_by(|left, right| right.0.cmp(&left.0).then(left.1.cmp(&right.1)));
    scored
        .into_iter()
        .map(|(_, index)| windows[index].clone())
        .collect()
}

fn score_window(window: &WindowInfo, needle: &str, needle_lower: Option<&str>) -> Option<i64> {
    let mut best = None;
    let bump = |best: &mut Option<i64>, value: i64| {
        *best = Some(best.unwrap_or(0).max(value));
    };
    if eq_ci(&window.title, needle, needle_lower) {
        bump(&mut best, 1_000_000);
    } else if starts_with_ci(&window.title, needle, needle_lower) {
        bump(&mut best, 800_000);
    } else if contains_ci(&window.title, needle, needle_lower) {
        bump(&mut best, 600_000);
    }
    if eq_ci(&window.app_name, needle, needle_lower) {
        bump(&mut best, 500_000);
    } else if contains_ci(&window.app_name, needle, needle_lower) {
        bump(&mut best, 400_000);
    }
    if !window.bundle_id.is_empty() && contains_ci(&window.bundle_id, needle, needle_lower) {
        bump(&mut best, 200_000);
    }
    best
}

fn eq_ci(haystack: &str, needle: &str, needle_lower: Option<&str>) -> bool {
    if haystack.is_ascii() && needle_lower.is_none() {
        haystack.eq_ignore_ascii_case(needle)
    } else {
        let nl = needle_lower.map_or_else(|| needle.to_lowercase(), str::to_owned);
        haystack.to_lowercase() == nl
    }
}

fn starts_with_ci(haystack: &str, needle: &str, needle_lower: Option<&str>) -> bool {
    if haystack.is_ascii() && needle_lower.is_none() {
        haystack
            .as_bytes()
            .get(..needle.len())
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case(needle.as_bytes()))
    } else {
        let nl = needle_lower.map_or_else(|| needle.to_lowercase(), str::to_owned);
        haystack.to_lowercase().starts_with(&nl)
    }
}

fn contains_ci(haystack: &str, needle: &str, needle_lower: Option<&str>) -> bool {
    if needle.is_empty() {
        return true;
    }
    if haystack.is_ascii() && needle_lower.is_none() {
        contains_ignore_ascii_case(haystack, needle)
    } else {
        let nl = needle_lower.map_or_else(|| needle.to_lowercase(), str::to_owned);
        haystack.to_lowercase().contains(&nl)
    }
}

fn contains_ignore_ascii_case(haystack: &str, needle: &str) -> bool {
    needle.is_empty()
        || haystack
            .as_bytes()
            .windows(needle.len())
            .any(|window| window.eq_ignore_ascii_case(needle.as_bytes()))
}

#[cfg_attr(not(any(target_os = "macos", test)), allow(dead_code))]
fn push_cg_fallback(
    rows: &mut Vec<WindowInfo>,
    cg: &[CgRecord],
    pid: i32,
    cg_name: &str,
    bundle_id: &str,
) {
    let mut index = 0usize;
    for window in cg
        .iter()
        .filter(|window| window.pid == pid && window.layer == 0)
    {
        if rows.len() >= MAX_LISTED_WINDOWS {
            break;
        }
        let clean_title = sanitize_ax_text(&window.title, MAX_AX_TITLE_CHARS);
        if is_decoration_title(&clean_title) {
            continue;
        }
        rows.push(WindowInfo {
            app_name: preferred_name("", cg_name),
            title: clean_title,
            pid,
            bundle_id: bundle_id.to_owned(),
            window_id: window.window_id,
            ax_index: index,
            minimized: !window.onscreen,
        });
        index += 1;
    }
}

#[cfg_attr(not(any(target_os = "macos", test)), allow(dead_code))]
fn take_window_id(cg: &[CgRecord], used: &mut HashSet<u32>, pid: i32, title: &str) -> u32 {
    let Some(record) = cg.iter().find(|record| {
        record.pid == pid
            && record.layer == 0
            && record.window_id != 0
            && !used.contains(&record.window_id)
            && record.title.trim() == title
    }) else {
        return 0;
    };
    used.insert(record.window_id);
    record.window_id
}

#[cfg_attr(not(any(target_os = "macos", test)), allow(dead_code))]
fn cg_window_is_candidate(window: &CgRecord, self_pid: u32, self_names: &[&str]) -> bool {
    window.pid > 0
        && window.layer == 0
        && visible_alpha(window.alpha)
        && !window.owner.trim().is_empty()
        && !is_own_process(window.pid, &window.owner, self_pid, self_names)
        && !is_system_chrome(&window.owner)
}

#[cfg_attr(not(any(target_os = "macos", test)), allow(dead_code))]
fn ax_window_listed(window: &AxWindow) -> bool {
    !is_decoration_title(&window.title)
        && !contains_ignore_ascii_case(&window.subrole, "separator")
        && !contains_ignore_ascii_case(&window.subrole, "decorative")
}

pub(crate) fn is_own_process(pid: i32, app_name: &str, self_pid: u32, self_names: &[&str]) -> bool {
    if u32::try_from(pid).ok() == Some(self_pid) {
        return true;
    }
    let app_name = app_name.trim();
    !app_name.is_empty()
        && self_names
            .iter()
            .any(|name| !name.is_empty() && app_name.eq_ignore_ascii_case(name))
}

pub(crate) fn is_system_chrome(name: &str) -> bool {
    let name = name.trim();
    SYSTEM_CHROME
        .iter()
        .any(|chrome| name.eq_ignore_ascii_case(chrome))
}

pub(crate) fn is_decoration_title(title: &str) -> bool {
    let title = title.trim();
    title.is_empty() || title == "Item-0" || title.eq_ignore_ascii_case("menubar")
}

#[cfg_attr(not(any(target_os = "macos", test)), allow(dead_code))]
fn visible_alpha(alpha: f64) -> bool {
    alpha.is_finite() && alpha > 0.01
}

#[cfg_attr(not(any(target_os = "macos", test)), allow(dead_code))]
fn preferred_name(primary: &str, fallback: &str) -> String {
    let primary = sanitize_ax_text(primary, MAX_AX_APP_NAME_CHARS);
    if primary.is_empty() {
        sanitize_ax_text(fallback, MAX_AX_APP_NAME_CHARS)
    } else {
        primary
    }
}

#[cfg_attr(not(any(target_os = "macos", test)), allow(dead_code))]
fn prefer_title(hint: &str, stored: &str) -> String {
    let hint = sanitize_ax_text(hint, MAX_AX_TITLE_CHARS);
    if hint.is_empty() {
        sanitize_ax_text(stored, MAX_AX_TITLE_CHARS)
    } else {
        hint
    }
}
