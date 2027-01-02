//! Host-facing Accessibility capability for windows, layouts, and menu bars.
//!
//! Frame math, window filtering, and menu-path checks are pure Rust and run on
//! every platform. Live CoreGraphics and Accessibility calls return
//! [`AxCallError::Unsupported`] outside macOS.

mod fixture;
mod platform;
pub mod sanitize;
mod task;
mod types;

#[cfg(test)]
mod ax_hardening_tests;
#[cfg(test)]
mod fixture_tests;

pub mod layout;
pub mod menu;
pub mod windows;

pub use layout::{
    AxRect, DisplayInfo, ScreenRect, WindowPreset, apply_window_preset, apply_window_preset_async,
    compute_preset_rect, list_displays, list_displays_async, set_window_frame,
    set_window_frame_async, visible_frame_to_ax_rect,
};
pub use menu::{
    collect_app_menu_bar, collect_app_menu_bar_async, invoke_menu_path, invoke_menu_path_async,
    invoke_menu_path_json, menu_path_from_json,
};
pub use spark_plugin_sdk::macos_ax::{
    AxApp, AxCallError, AxWindow, CgWindow, MenuCollect, PlatformAccess, UiNode,
    accessibility_permission_item, ax_error_message, platform_access,
};
pub use windows::{
    WindowInfo, focus_window, focus_window_async, list_windows, list_windows_async, rank_windows,
};
