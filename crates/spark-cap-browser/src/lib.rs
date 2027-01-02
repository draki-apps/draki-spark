//! Live browser tabs, frontmost page extraction, cross-OS profile discovery,
//! and hardened read-only bookmarks & SQLite history readers.
//!
//! Closed browsers are never launched. AppleScript is bounded to 350ms and the
//! child is killed on drop. Scripts only name browsers from a fixed allowlist,
//! every process is spawned with argv (no shell), symlinks are rejected across
//! profile/bookmark/SQLite paths, and live browser databases are never locked.

pub mod bookmarks;
mod catalog;
mod cdp;
mod firefox_lz4;
mod fixture;
mod fs_guard;
pub mod history;
mod html;
mod parse;
mod platform;
pub mod profiles;
mod script;
mod sort;
mod sqlite_snapshot;
mod tabs;

#[cfg(test)]
mod browser_hardening_tests;
#[cfg(test)]
mod firefox_lz4_tests;
#[cfg(test)]
mod fixture_tests;

pub use bookmarks::{
    BrowserBookmark, MAX_BOOKMARK_FOLDER_DEPTH, MAX_BOOKMARKS_JSON_BYTES,
    MAX_BOOKMARKS_PER_PROFILE, MAX_TOTAL_BOOKMARKS, collect_browser_bookmarks,
    collect_browser_bookmarks_in, parse_chromium_bookmarks_json, read_chromium_bookmarks_file,
    read_firefox_bookmarks_sqlite,
};
pub use catalog::{ActiveBrowserTab, BrowserTab};
pub use history::{
    BrowserHistoryEntry, MAX_HISTORY_ROWS_PER_DB, MAX_TOTAL_HISTORY_ROWS, collect_browser_history,
    collect_browser_history_in, read_chromium_history_sqlite, read_firefox_history_sqlite,
    read_safari_history_sqlite,
};
pub use html::{ActiveTabPage, MAX_EXTRACTED_HTML_BYTES, read_active_tab_page_html};
pub use parse::{
    MAX_OPEN_TABS_PER_BROWSER, MAX_TAB_TITLE_CHARS, MAX_TAB_URL_BYTES, MAX_TOTAL_OPEN_TABS,
    sanitize_http_url, sanitize_listed_url, sanitize_page_url, sanitize_single_line_title,
    sanitize_tab_title,
};
pub use profiles::{
    BrowserProfileKind, DiscoveredProfile, HostPlatform, MAX_PROFILES_PER_ROOT,
    discover_browser_profiles, discover_browser_profiles_in,
};
pub use sort::sort_open_tabs;
pub use sqlite_snapshot::{MAX_BROWSER_SQLITE_BYTES, SQLITE_BUSY_TIMEOUT, SQLITE_QUERY_TIMEOUT};
pub use tabs::{
    FocusTarget, focus_browser_tab, is_supported_browser, list_open_tabs, parse_focus_target,
    probe_active_tab_for_app,
};

pub use spark_plugin_sdk::browser_config::{
    BrowserSourceCard, BrowserSourceStore, ChromiumInstall, EnabledBrowsers, chromium_installs,
    firefox_profiles_dir, safari_bookmarks_path, safari_history_path,
};
