use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::Context;
use serde::{Deserialize, Serialize};

use super::commands::{HotkeyCommands, LiveCommands};
use super::document::{HotkeySnapshot, SPOTLIGHT_HOTKEY_ID, parse_hotkey_document};

const DEFAULTS: &str = "/usr/bin/defaults";
const PLUTIL: &str = "/usr/bin/plutil";
const OPEN: &str = "/usr/bin/open";
const ACTIVATE_SETTINGS: &str =
    "/System/Library/PrivateFrameworks/SystemAdministration.framework/Resources/activateSettings";
const KEYBOARD_SETTINGS_URL: &str =
    "x-apple.systempreferences:com.apple.Keyboard-Settings.extension";
const HOTKEY_FILE: &str = "hotkey.json";
const DEFAULT_SHORTCUT: &str = "Alt+Space";
const SPOTLIGHT_SHORTCUT: &str = "Cmd+Space";

/// How Spark claims a global shortcut relative to macOS Spotlight.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum HotkeyStrategy {
    ReplaceSpotlight,
    Custom { shortcut: String },
}

/// Live Spotlight conflict report plus the shortcut Spark will register.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpotlightConflictStatus {
    pub macos_spotlight_enabled: bool,
    pub input_source_conflict: bool,
    pub active_hotkey: String,
    pub strategy: HotkeyStrategy,
    pub needs_onboarding: bool,
    pub spotlight_disabled_by_spark: bool,
    pub guidance: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct HotkeyState {
    active_hotkey: String,
    strategy: HotkeyStrategy,
    needs_onboarding: bool,
    spotlight_disabled_by_spark: bool,
}

impl Default for HotkeyState {
    fn default() -> Self {
        Self {
            active_hotkey: DEFAULT_SHORTCUT.to_string(),
            strategy: HotkeyStrategy::Custom {
                shortcut: DEFAULT_SHORTCUT.to_string(),
            },
            needs_onboarding: true,
            spotlight_disabled_by_spark: false,
        }
    }
}

/// Persists `hotkey.json` and applies confirmed Spotlight shortcut changes.
pub struct HotkeySetupManager {
    config_dir: PathBuf,
    state: HotkeyState,
    commands: Box<dyn HotkeyCommands>,
}

impl HotkeySetupManager {
    /// Loads `hotkey.json` or the Alt+Space onboarding default.
    ///
    /// A saved [`HotkeyStrategy::ReplaceSpotlight`] choice is preserved.
    pub fn load_or_default(config_dir: &Path) -> Self {
        Self::from_parts(config_dir, Box::new(LiveCommands))
    }

    /// Reads Spotlight symbolic hotkeys without changing them.
    ///
    /// Missing commands and non-macOS hosts report both conflict flags as `false`.
    pub fn inspect_status(&self) -> SpotlightConflictStatus {
        let snapshot = self.snapshot();
        self.status_from(snapshot)
    }

    /// Parses an exported macOS symbolic-hotkeys JSON or XML plist document against this
    /// manager's saved state without invoking external OS tools.
    pub fn inspect_document(&self, document: &str) -> anyhow::Result<SpotlightConflictStatus> {
        let snapshot = parse_hotkey_document(document)
            .context("spotlight plist document could not be parsed")?;
        Ok(self.status_from(snapshot))
    }

    /// Opens Keyboard settings so the user can move Input Sources off `Cmd+Space`.
    pub fn open_macos_keyboard_settings() -> anyhow::Result<()> {
        if !cfg!(target_os = "macos") {
            anyhow::bail!("macOS Keyboard settings can only be opened on macOS");
        }
        let status = Command::new(OPEN)
            .arg(KEYBOARD_SETTINGS_URL)
            .status()
            .context("failed to open macOS Keyboard settings")?;
        if status.success() {
            Ok(())
        } else {
            anyhow::bail!("open exited with {status}")
        }
    }

    /// Disables Spotlight symbolic hotkey 64 after an explicit user confirmation.
    pub fn disable_macos_spotlight_hotkey(&mut self) -> anyhow::Result<SpotlightConflictStatus> {
        let snapshot = self.snapshot();
        self.write_spotlight_enabled(false, snapshot.spotlight_parameters)?;
        self.state.strategy = HotkeyStrategy::ReplaceSpotlight;
        self.state.active_hotkey = SPOTLIGHT_SHORTCUT.to_string();
        self.state.needs_onboarding = false;
        self.state.spotlight_disabled_by_spark = true;
        self.save()?;
        Ok(self.inspect_status())
    }

    /// Restores Spotlight symbolic hotkey 64 and returns Spark to `Alt+Space`.
    pub fn restore_macos_spotlight_hotkey(&mut self) -> anyhow::Result<SpotlightConflictStatus> {
        let snapshot = self.snapshot();
        self.write_spotlight_enabled(true, snapshot.spotlight_parameters)?;
        self.state.strategy = HotkeyStrategy::Custom {
            shortcut: DEFAULT_SHORTCUT.to_string(),
        };
        self.state.active_hotkey = DEFAULT_SHORTCUT.to_string();
        self.state.needs_onboarding = false;
        self.state.spotlight_disabled_by_spark = false;
        self.save()?;
        Ok(self.inspect_status())
    }

    /// Selects a non-empty custom shortcut and finishes onboarding.
    pub fn set_custom_hotkey(&mut self, shortcut: &str) -> anyhow::Result<SpotlightConflictStatus> {
        let shortcut = shortcut.trim();
        if shortcut.is_empty() {
            anyhow::bail!("shortcut must not be empty");
        }
        self.state.strategy = HotkeyStrategy::Custom {
            shortcut: shortcut.to_string(),
        };
        self.state.active_hotkey = shortcut.to_string();
        self.state.needs_onboarding = false;
        self.save()?;
        Ok(self.inspect_status())
    }

    /// Marks onboarding finished without changing the selected shortcut.
    pub fn complete_onboarding(&mut self) -> anyhow::Result<()> {
        self.state.needs_onboarding = false;
        self.save()
    }

    /// Shortcut Spark should register with the global hotkey plugin.
    pub fn active_hotkey(&self) -> &str {
        &self.state.active_hotkey
    }

    fn from_parts(config_dir: &Path, commands: Box<dyn HotkeyCommands>) -> Self {
        let state = load_state(&config_dir.join(HOTKEY_FILE)).unwrap_or_default();
        Self {
            config_dir: config_dir.to_path_buf(),
            state,
            commands,
        }
    }

    fn snapshot(&self) -> HotkeySnapshot {
        if self.commands.is_live() && !cfg!(target_os = "macos") {
            return HotkeySnapshot::unknown();
        }
        self.read_hotkey_document()
            .as_deref()
            .and_then(parse_hotkey_document)
            .unwrap_or_else(HotkeySnapshot::unknown)
    }

    fn read_hotkey_document(&self) -> Option<String> {
        if let Ok(exported) = self
            .commands
            .output(DEFAULTS, &["export", "com.apple.symbolichotkeys", "-"])
        {
            let trimmed = exported.trim();
            if trimmed.starts_with('{')
                || trimmed.starts_with("<?xml")
                || trimmed.contains("AppleSymbolicHotKeys")
            {
                if trimmed.starts_with('{') {
                    return Some(exported);
                }
                if let Ok(json) = self.commands.output_with_stdin(
                    PLUTIL,
                    &["-convert", "json", "-o", "-", "-"],
                    exported.as_bytes(),
                ) {
                    return Some(json);
                }
            }
        }
        self.commands
            .output(
                DEFAULTS,
                &["read", "com.apple.symbolichotkeys", "AppleSymbolicHotKeys"],
            )
            .ok()
    }

    fn write_spotlight_enabled(&self, enabled: bool, parameters: [i64; 3]) -> anyhow::Result<()> {
        if self.commands.is_live() && !cfg!(target_os = "macos") {
            anyhow::bail!("macOS Spotlight hotkeys can only be changed on macOS");
        }
        let xml = spotlight_hotkey_xml(enabled, parameters);
        self.commands
            .output(
                DEFAULTS,
                &[
                    "write",
                    "com.apple.symbolichotkeys",
                    "AppleSymbolicHotKeys",
                    "-dict-add",
                    SPOTLIGHT_HOTKEY_ID,
                    &xml,
                ],
            )
            .context("failed to update macOS Spotlight symbolic hotkey 64")?;
        self.commands
            .output(ACTIVATE_SETTINGS, &["-u"])
            .context("failed to refresh macOS symbolic hotkeys")?;
        Ok(())
    }

    fn status_from(&self, snapshot: HotkeySnapshot) -> SpotlightConflictStatus {
        SpotlightConflictStatus {
            macos_spotlight_enabled: snapshot.spotlight_enabled,
            input_source_conflict: snapshot.input_source_conflict,
            active_hotkey: self.state.active_hotkey.clone(),
            strategy: self.state.strategy.clone(),
            needs_onboarding: self.state.needs_onboarding,
            spotlight_disabled_by_spark: self.state.spotlight_disabled_by_spark,
            guidance: guidance(&self.state, &snapshot),
        }
    }

    fn save(&self) -> anyhow::Result<()> {
        std::fs::create_dir_all(&self.config_dir).with_context(|| {
            format!(
                "failed to create hotkey config directory {}",
                self.config_dir.display()
            )
        })?;
        let path = self.config_dir.join(HOTKEY_FILE);
        let json =
            serde_json::to_string_pretty(&self.state).context("failed to encode hotkey.json")?;
        let temporary = self.config_dir.join("hotkey.json.tmp");
        std::fs::write(&temporary, format!("{json}\n")).context("failed to write hotkey.json")?;
        std::fs::rename(&temporary, &path).context("failed to replace hotkey.json")?;
        Ok(())
    }
}

fn load_state(path: &Path) -> Option<HotkeyState> {
    let text = std::fs::read_to_string(path).ok()?;
    serde_json::from_str(&text).ok()
}

fn guidance(state: &HotkeyState, snapshot: &HotkeySnapshot) -> String {
    let mut parts = Vec::new();
    if state.needs_onboarding {
        parts.push(
            "Choose Cmd+Space by disabling macOS Spotlight, or keep a custom shortcut such as Alt+Space."
                .to_string(),
        );
    }
    if snapshot.spotlight_enabled {
        parts.push("macOS Spotlight is currently using Cmd+Space.".to_string());
    } else if state.spotlight_disabled_by_spark {
        parts.push(
            "Spark disabled the macOS Spotlight shortcut. Restore it if you want Spotlight back on Cmd+Space."
                .to_string(),
        );
    } else {
        parts.push("macOS Spotlight shortcut is not enabled.".to_string());
    }
    if snapshot.input_source_conflict {
        parts.push(
            "Input Sources (symbolic hotkeys 60/61) also use Cmd+Space. Open Keyboard settings and change the input source shortcut."
                .to_string(),
        );
    }
    if state.active_hotkey.eq_ignore_ascii_case(SPOTLIGHT_SHORTCUT) && snapshot.spotlight_enabled {
        parts.push(
            "Spark is set to Cmd+Space while Spotlight still owns that shortcut. Disable Spotlight or pick another shortcut."
                .to_string(),
        );
    }
    parts.push(format!("Spark active hotkey: {}.", state.active_hotkey));
    parts.join(" ")
}

fn spotlight_hotkey_xml(enabled: bool, parameters: [i64; 3]) -> String {
    let flag = if enabled { "<true/>" } else { "<false/>" };
    format!(
        "<dict><key>enabled</key>{flag}<key>value</key><dict><key>parameters</key><array><integer>{}</integer><integer>{}</integer><integer>{}</integer></array><key>type</key><string>standard</string></dict></dict>",
        parameters[0], parameters[1], parameters[2]
    )
}

#[cfg(test)]
mod tests;
