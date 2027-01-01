//! Live browser tabs and the frontmost page.
//!
//! Closed browsers are never launched. AppleScript is bounded to 350ms and the
//! child is killed on drop. Scripts only name browsers from a fixed allowlist,
//! and every process is spawned with argv (no shell).

mod catalog;
mod cdp;
mod firefox_lz4;
mod fixture;
mod html;
mod parse;
mod platform;
mod script;
mod sort;
mod tabs;

#[cfg(test)]
mod firefox_lz4_tests;
#[cfg(test)]
mod fixture_tests;

pub use catalog::{ActiveBrowserTab, BrowserTab};
pub use html::{ActiveTabPage, read_active_tab_page_html};
pub use sort::sort_open_tabs;
pub use tabs::{
    FocusTarget, focus_browser_tab, is_supported_browser, list_open_tabs, parse_focus_target,
    probe_active_tab_for_app,
};

pub use spark_plugin_sdk::browser_config::{
    BrowserSourceCard, BrowserSourceStore, ChromiumInstall, EnabledBrowsers, chromium_installs,
    firefox_profiles_dir, safari_bookmarks_path, safari_history_path,
};
