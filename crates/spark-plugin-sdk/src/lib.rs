//! Shared foundation for native Spark plugin crates.
//!
//! Built-in plugins depend on this crate for launcher item helpers, read-only
//! SQLite snapshots, browser source switches, and the macOS Accessibility bridge.

pub mod browser_config;
pub mod macos_ax;
pub mod sqlite_io;
pub mod util;

pub use browser_config::BrowserSourceCard;
