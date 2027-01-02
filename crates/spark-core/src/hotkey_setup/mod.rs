//! OS-aware first-run hotkey onboarding and persisted Spark launcher shortcut strategy.

mod commands;
mod document;
mod guidance;
mod manager;

pub use guidance::{HotkeyPlatform, format_registration_issue, normalize_shortcut_tokens};
pub use manager::{HotkeySetupManager, HotkeyStrategy, SpotlightConflictStatus};
