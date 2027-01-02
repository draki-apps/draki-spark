//! OS-aware first-run hotkey onboarding, cross-OS shortcut validation, and conflict detection.

mod commands;
mod conflict;
mod document;
mod guidance;
mod manager;
mod shortcut;
#[cfg(test)]
mod tests_shortcut;

pub use conflict::{OsConflictKind, OsHotkeyConflict, detect_os_hotkey_conflict};
pub use guidance::{HotkeyPlatform, format_registration_issue, normalize_shortcut_tokens};
pub use manager::{HotkeySetupManager, HotkeyStrategy, SpotlightConflictStatus};
pub use shortcut::{
    CanonicalModifiers, ParsedShortcut, parse_shortcut_chord, validate_and_normalize_shortcut,
};
