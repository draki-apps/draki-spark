use serde::{Deserialize, Serialize};

/// AppKit rectangle. Origin is the bottom-left of the primary display; Y grows upward.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ScreenRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// Accessibility rectangle. Origin is the top-left of the primary display; Y grows downward.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct AxRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// One display. `visible_ax` is the menu-bar and Dock-aware frame in Accessibility space.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DisplayInfo {
    pub id: u32,
    pub primary: bool,
    pub scale: f64,
    pub frame: ScreenRect,
    pub visible_frame: ScreenRect,
    pub visible_ax: AxRect,
}

/// CoreGraphics window row consumed by the cross-platform filter.
#[cfg_attr(not(any(target_os = "macos", test)), allow(dead_code))]
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct CgRecord {
    pub window_id: u32,
    pub pid: i32,
    pub owner: String,
    pub title: String,
    pub layer: i32,
    pub onscreen: bool,
    pub alpha: f64,
}
