use std::path::{Path, PathBuf};

use anyhow::Context;
use serde::{Deserialize, Serialize};

use super::commands::{HotkeyCommands, LiveCommands, command_output};
use super::document::{HotkeySnapshot, SPOTLIGHT_HOTKEY_ID, parse_hotkey_document};
use super::guidance::{HotkeyPlatform, build_guidance};
use super::shortcut::validate_and_normalize_shortcut;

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
const MAX_HOTKEY_STATE_BYTES: u64 = 64 * 1024;

/// How Spark claims a global shortcut relative to macOS Spotlight.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum HotkeyStrategy {
    ReplaceSpotlight,
    Custom { shortcut: String },
}

/// Live hotkey conflict report plus OS-aware guidance and the shortcut Spark will register.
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

/// Persists `hotkey.json`, generates OS-aware guidance, and applies confirmed Spotlight changes.
pub struct HotkeySetupManager {
    config_dir: PathBuf,
    state: HotkeyState,
    platform: HotkeyPlatform,
    commands: Box<dyn HotkeyCommands>,
}

impl HotkeySetupManager {
    /// Loads `hotkey.json` or the `Alt+Space` onboarding default for the active OS.
    ///
    /// A saved [`HotkeyStrategy::ReplaceSpotlight`] choice is preserved.
    pub fn load_or_default(config_dir: &Path) -> Self {
        Self::from_parts_for_platform(
            config_dir,
            HotkeyPlatform::current(),
            Box::new(LiveCommands),
        )
    }

    /// Loads `hotkey.json` targeting an explicit [`HotkeyPlatform`] for deterministic testing.
    pub fn load_for_platform(config_dir: &Path, platform: HotkeyPlatform) -> Self {
        Self::from_parts_for_platform(config_dir, platform, Box::new(LiveCommands))
    }

    /// Reads Spotlight symbolic hotkeys (on macOS) and returns OS-aware guidance without mutating OS settings.
    ///
    /// Missing commands and non-macOS hosts report both conflict flags as `false`.
    pub fn inspect_status(&self) -> SpotlightConflictStatus {
        let snapshot = self.snapshot();
        self.status_from(self.platform, snapshot)
    }

    /// Returns the OS-aware hotkey guidance string for the current state.
    pub fn guidance(&self) -> String {
        self.inspect_status().guidance
    }

    /// Parses an exported macOS symbolic-hotkeys JSON, XML plist, or legacy ASCII plist
    /// document against this manager's saved state without invoking external OS tools.
    pub fn inspect_document(&self, document: &str) -> anyhow::Result<SpotlightConflictStatus> {
        let snapshot = parse_hotkey_document(document)
            .context("spotlight plist document could not be parsed")?;
        Ok(self.status_from(HotkeyPlatform::Macos, snapshot))
    }

    /// Opens macOS Keyboard settings so the user can move Input Sources off `Cmd+Space`.
    pub fn open_macos_keyboard_settings() -> anyhow::Result<()> {
        if !cfg!(target_os = "macos") {
            anyhow::bail!("macOS Keyboard settings can only be opened on macOS");
        }
        let _ = command_output(OPEN, &[KEYBOARD_SETTINGS_URL], None)
            .context("failed to open macOS Keyboard settings")?;
        Ok(())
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

    /// Validates, normalizes token spacing, and persists a custom global shortcut.
    pub fn set_custom_hotkey(&mut self, shortcut: &str) -> anyhow::Result<SpotlightConflictStatus> {
        let (cleaned, _) = validate_and_normalize_shortcut(shortcut, self.platform)?;
        self.state.strategy = HotkeyStrategy::Custom {
            shortcut: cleaned.clone(),
        };
        self.state.active_hotkey = cleaned;
        self.state.needs_onboarding = false;
        self.save()?;
        Ok(self.inspect_status())
    }

    /// Marks onboarding finished without changing the selected shortcut.
    pub fn complete_onboarding(&mut self) -> anyhow::Result<()> {
        self.state.needs_onboarding = false;
        self.save()
    }

    /// Persists onboarding dismissal (`needs_onboarding = false`) and returns updated status.
    pub fn dismiss_onboarding(&mut self) -> anyhow::Result<SpotlightConflictStatus> {
        self.complete_onboarding()?;
        Ok(self.inspect_status())
    }

    /// Shortcut Spark should register with the global hotkey plugin.
    pub fn active_hotkey(&self) -> &str {
        &self.state.active_hotkey
    }

    #[cfg(test)]
    fn from_parts(config_dir: &Path, commands: Box<dyn HotkeyCommands>) -> Self {
        Self::from_parts_for_platform(config_dir, HotkeyPlatform::Macos, commands)
    }

    fn from_parts_for_platform(
        config_dir: &Path,
        platform: HotkeyPlatform,
        commands: Box<dyn HotkeyCommands>,
    ) -> Self {
        let state = load_state(&config_dir.join(HOTKEY_FILE), platform).unwrap_or_default();
        Self {
            config_dir: config_dir.to_path_buf(),
            state,
            platform,
            commands,
        }
    }

    fn snapshot(&self) -> HotkeySnapshot {
        if self.platform != HotkeyPlatform::Macos
            || (self.commands.is_live() && !cfg!(target_os = "macos"))
        {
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
                return Some(exported);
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
        if self.platform != HotkeyPlatform::Macos
            || (self.commands.is_live() && !cfg!(target_os = "macos"))
        {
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

    fn status_from(
        &self,
        platform: HotkeyPlatform,
        snapshot: HotkeySnapshot,
    ) -> SpotlightConflictStatus {
        SpotlightConflictStatus {
            macos_spotlight_enabled: snapshot.spotlight_enabled,
            input_source_conflict: snapshot.input_source_conflict,
            active_hotkey: self.state.active_hotkey.clone(),
            strategy: self.state.strategy.clone(),
            needs_onboarding: self.state.needs_onboarding,
            spotlight_disabled_by_spark: self.state.spotlight_disabled_by_spark,
            guidance: build_guidance(
                platform,
                &self.state.active_hotkey,
                self.state.needs_onboarding,
                self.state.spotlight_disabled_by_spark,
                &snapshot,
            ),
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

fn load_state(path: &Path, platform: HotkeyPlatform) -> Option<HotkeyState> {
    let meta = std::fs::metadata(path).ok()?;
    if meta.len() > MAX_HOTKEY_STATE_BYTES {
        return None;
    }
    let text = std::fs::read_to_string(path).ok()?;
    let mut parsed: HotkeyState = serde_json::from_str(&text).ok()?;
    match &mut parsed.strategy {
        HotkeyStrategy::ReplaceSpotlight => {
            parsed.active_hotkey = SPOTLIGHT_SHORTCUT.to_string();
        }
        HotkeyStrategy::Custom { shortcut } => {
            let candidate = if parsed.active_hotkey.trim().is_empty() {
                shortcut.as_str()
            } else {
                parsed.active_hotkey.as_str()
            };
            let (cleaned, _) = validate_and_normalize_shortcut(candidate, platform).ok()?;
            *shortcut = cleaned.clone();
            parsed.active_hotkey = cleaned;
        }
    }
    Some(parsed)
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
