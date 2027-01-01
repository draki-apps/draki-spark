//! macOS Spotlight `Cmd+Space` onboarding and persisted Spark hotkey strategy.

mod commands;
mod document;
mod manager;

pub use manager::{HotkeySetupManager, HotkeyStrategy, SpotlightConflictStatus};
