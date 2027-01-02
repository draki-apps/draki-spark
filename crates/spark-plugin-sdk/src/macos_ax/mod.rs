//! macOS Accessibility and CoreGraphics helpers with no third-party crates.
//!
//! Owned CoreFoundation values are wrapped in `CfRef` and released exactly once.
//! Other platforms compile the same Rust API and report [`PlatformAccess::Unsupported`].

use std::fmt;
use std::time::{Duration, Instant};

use spark_core::{ItemAction, ItemKind, SearchItem};

use crate::util::{self, ItemDraft};

#[cfg(target_os = "macos")]
mod ffi;
#[cfg(target_os = "macos")]
mod menu;
#[cfg(target_os = "macos")]
mod windows;

#[cfg(test)]
mod tests;

pub const ACCESSIBILITY_SETTINGS_URL: &str =
    "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility";

pub const MENU_WALK_TIMEOUT: Duration = Duration::from_millis(250);
pub const MENU_MAX_DEPTH: usize = 5;
pub const MENU_MAX_NODES: usize = 800;
pub const WINDOW_SCAN_BUDGET: Duration = Duration::from_millis(800);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PlatformAccess {
    Ready,
    Untrusted,
    Unsupported,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AxCallError {
    Unsupported,
    Untrusted,
    Failed(String),
}

impl fmt::Display for AxCallError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unsupported => f.write_str("Accessibility is only supported on macOS"),
            Self::Untrusted => write!(
                f,
                "Accessibility permission is required. Open {ACCESSIBILITY_SETTINGS_URL}"
            ),
            Self::Failed(detail) => {
                let trimmed = detail.trim();
                if trimmed.is_empty() {
                    f.write_str("Accessibility call failed")
                } else {
                    f.write_str(&util::truncate_chars_cow(trimmed, 180))
                }
            }
        }
    }
}

impl std::error::Error for AxCallError {}

#[derive(Debug, Clone, PartialEq)]
pub struct CgWindow {
    pub pid: i32,
    pub owner: String,
    pub title: String,
    pub layer: i32,
    pub onscreen: bool,
    pub alpha: f64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AxWindow {
    pub title: String,
    pub minimized: bool,
    pub subrole: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AxApp {
    pub pid: i32,
    pub app_name: String,
    pub windows: Vec<AxWindow>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UiNode {
    pub role: String,
    pub title: String,
    pub enabled: bool,
    pub separator: bool,
    pub cmd_char: String,
    pub cmd_modifiers: i64,
    pub cmd_glyph: i64,
    pub cmd_virtual_key: i64,
    pub children: Vec<UiNode>,
}

impl UiNode {
    pub fn new(role: &str, title: &str) -> Self {
        Self {
            role: role.to_owned(),
            title: title.to_owned(),
            enabled: true,
            separator: false,
            cmd_char: String::new(),
            cmd_modifiers: 0,
            cmd_glyph: 0,
            cmd_virtual_key: -1,
            children: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MenuCollect {
    pub root: UiNode,
    pub timed_out: bool,
    pub hit_node_limit: bool,
}

#[inline]
pub fn walk_expired(started: Instant, timeout: Duration, now: Instant) -> bool {
    now.saturating_duration_since(started) >= timeout
}

pub fn accessibility_permission_item(
    plugin_id: &str,
    icon_key: &str,
    subtitle: &str,
) -> SearchItem {
    util::draft_item(ItemDraft {
        id: format!("{plugin_id}:accessibility"),
        title: "Grant Accessibility Permission".to_owned(),
        subtitle: subtitle.to_owned(),
        kind: ItemKind::SystemSetting,
        icon_key: icon_key.to_owned(),
        path: None,
        preview_text: None,
        badge: None,
        score: 1,
        primary: ItemAction::OpenUrl {
            url: ACCESSIBILITY_SETTINGS_URL.to_owned(),
        },
        secondary: Vec::new(),
    })
}

pub fn platform_access() -> PlatformAccess {
    #[cfg(target_os = "macos")]
    {
        ffi::platform_access()
    }
    #[cfg(not(target_os = "macos"))]
    {
        PlatformAccess::Unsupported
    }
}

pub fn copy_cg_windows() -> Vec<CgWindow> {
    #[cfg(target_os = "macos")]
    {
        windows::copy_cg_windows()
    }
    #[cfg(not(target_os = "macos"))]
    {
        Vec::new()
    }
}

pub fn copy_ax_app(pid: i32) -> AxApp {
    #[cfg(target_os = "macos")]
    {
        windows::copy_ax_app(pid)
    }
    #[cfg(not(target_os = "macos"))]
    {
        AxApp {
            pid,
            app_name: String::new(),
            windows: Vec::new(),
        }
    }
}

pub fn focus_window(pid: i32, index: usize, title: &str) -> Result<String, AxCallError> {
    #[cfg(target_os = "macos")]
    {
        windows::focus_window(pid, index, title)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (pid, index, title);
        Err(AxCallError::Unsupported)
    }
}

pub fn collect_menu(pid: i32) -> Result<MenuCollect, AxCallError> {
    #[cfg(target_os = "macos")]
    {
        menu::collect_menu(pid)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = pid;
        Err(AxCallError::Unsupported)
    }
}

pub fn press_menu_path(pid: i32, path: &[usize]) -> Result<String, AxCallError> {
    #[cfg(target_os = "macos")]
    {
        menu::press_menu_path(pid, path)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (pid, path);
        Err(AxCallError::Unsupported)
    }
}

pub fn ax_error_message(err: &AxCallError, action: &str) -> String {
    match err {
        AxCallError::Unsupported => format!("{action} is only supported on macOS"),
        AxCallError::Untrusted => {
            format!("Accessibility permission is required. Open {ACCESSIBILITY_SETTINGS_URL}")
        }
        AxCallError::Failed(detail) => {
            let trimmed = detail.trim();
            if trimmed.is_empty() {
                format!("{action} failed")
            } else {
                format!(
                    "{action} failed: {}",
                    util::truncate_chars_cow(trimmed, 180)
                )
            }
        }
    }
}

/// Choose the Accessibility window that still matches a previously shown row.
///
/// Title wins when the list shifts. The original index is used only when that slot
/// is still non-empty. Empty titles never count as a match.
pub fn pick_window_index<S: AsRef<str>>(titles: &[S], index: usize, title: &str) -> Option<usize> {
    let wanted = title.trim();
    if !wanted.is_empty()
        && let Some(current) = titles.get(index)
        && current.as_ref().trim() == wanted
    {
        return Some(index);
    }
    if !wanted.is_empty()
        && let Some(found) = titles
            .iter()
            .position(|candidate| candidate.as_ref().trim() == wanted)
    {
        return Some(found);
    }
    if let Some(current) = titles.get(index)
        && !current.as_ref().trim().is_empty()
    {
        return Some(index);
    }
    None
}
