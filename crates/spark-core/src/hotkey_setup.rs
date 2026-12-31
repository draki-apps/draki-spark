//! macOS Spotlight `Cmd+Space` onboarding and persisted Spark hotkey strategy.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
#[cfg(test)]
use std::sync::Mutex;

use anyhow::Context;
use serde::{Deserialize, Serialize};

const DEFAULTS: &str = "/usr/bin/defaults";
const PLUTIL: &str = "/usr/bin/plutil";
const OPEN: &str = "/usr/bin/open";
const ACTIVATE_SETTINGS: &str =
    "/System/Library/PrivateFrameworks/SystemAdministration.framework/Resources/activateSettings";
const KEYBOARD_SETTINGS_URL: &str =
    "x-apple.systempreferences:com.apple.Keyboard-Settings.extension";
const HOTKEY_FILE: &str = "hotkey.json";
const SPOTLIGHT_HOTKEY_ID: &str = "64";
const DEFAULT_SHORTCUT: &str = "Alt+Space";
const SPOTLIGHT_SHORTCUT: &str = "Cmd+Space";
const DEFAULT_SPOTLIGHT_PARAMETERS: [i64; 3] = [65535, 49, 1_048_576];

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

struct HotkeySnapshot {
    spotlight_enabled: bool,
    input_source_conflict: bool,
    spotlight_parameters: [i64; 3],
}

trait HotkeyCommands: Send + Sync {
    fn output(&self, program: &str, args: &[&str]) -> anyhow::Result<String>;
    fn output_with_stdin(
        &self,
        program: &str,
        args: &[&str],
        stdin: &[u8],
    ) -> anyhow::Result<String>;
    fn is_live(&self) -> bool;

    #[cfg(test)]
    fn recorded_calls(&self) -> Vec<Vec<String>> {
        Vec::new()
    }
}

struct LiveCommands;

impl HotkeyCommands for LiveCommands {
    fn output(&self, program: &str, args: &[&str]) -> anyhow::Result<String> {
        command_output(program, args, None)
    }

    fn output_with_stdin(
        &self,
        program: &str,
        args: &[&str],
        stdin: &[u8],
    ) -> anyhow::Result<String> {
        command_output(program, args, Some(stdin))
    }

    fn is_live(&self) -> bool {
        true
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

impl HotkeySnapshot {
    fn unknown() -> Self {
        Self {
            spotlight_enabled: false,
            input_source_conflict: false,
            spotlight_parameters: DEFAULT_SPOTLIGHT_PARAMETERS,
        }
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

fn command_output(
    program: &str,
    args: &[&str],
    stdin_bytes: Option<&[u8]>,
) -> anyhow::Result<String> {
    let mut command = Command::new(program);
    command
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if stdin_bytes.is_some() {
        command.stdin(Stdio::piped());
    }
    let mut child = command
        .spawn()
        .with_context(|| format!("failed to spawn {program}"))?;
    if let Some(bytes) = stdin_bytes
        && let Some(mut stdin) = child.stdin.take()
    {
        use std::io::Write;
        stdin
            .write_all(bytes)
            .with_context(|| format!("failed to write stdin for {program}"))?;
    }
    let output = child
        .wait_with_output()
        .with_context(|| format!("failed to wait for {program}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        anyhow::bail!("{program} failed with {}: {stderr}", output.status);
    }
    String::from_utf8(output.stdout).context("command output was not utf-8")
}

fn parse_hotkey_document(text: &str) -> Option<HotkeySnapshot> {
    let trimmed = text.trim();
    if trimmed.starts_with('{') {
        parse_hotkey_json(trimmed).or_else(|| parse_hotkey_legacy(trimmed))
    } else {
        parse_hotkey_legacy(trimmed)
    }
}

fn parse_hotkey_json(text: &str) -> Option<HotkeySnapshot> {
    let value: serde_json::Value = serde_json::from_str(text).ok()?;
    let root = value.get("AppleSymbolicHotKeys").cloned().unwrap_or(value);
    let entries = root.as_object()?;
    let spotlight = entries.get(SPOTLIGHT_HOTKEY_ID).map(parse_record);
    let spotlight_enabled = spotlight
        .as_ref()
        .map(|record| record.enabled)
        .unwrap_or(true);
    let spotlight_parameters = spotlight
        .as_ref()
        .and_then(|record| record.parameters)
        .unwrap_or(DEFAULT_SPOTLIGHT_PARAMETERS);
    let input_source_conflict = ["60", "61"].into_iter().any(|id| {
        entries
            .get(id)
            .map(parse_record)
            .is_some_and(|record| record.enabled && record.parameters.is_some_and(is_cmd_space))
    });
    Some(HotkeySnapshot {
        spotlight_enabled,
        input_source_conflict,
        spotlight_parameters,
    })
}

struct ParsedRecord {
    enabled: bool,
    parameters: Option<[i64; 3]>,
}

fn parse_record(value: &serde_json::Value) -> ParsedRecord {
    let enabled = value.get("enabled").map(parse_flag).unwrap_or(true);
    let parameters = value
        .pointer("/value/parameters")
        .and_then(serde_json::Value::as_array)
        .and_then(|values| {
            let numbers: Vec<i64> = values.iter().filter_map(json_i64).collect();
            (numbers.len() >= 3).then_some([numbers[0], numbers[1], numbers[2]])
        });
    ParsedRecord {
        enabled,
        parameters,
    }
}

fn parse_flag(value: &serde_json::Value) -> bool {
    match value {
        serde_json::Value::Bool(enabled) => *enabled,
        serde_json::Value::Number(number) => number.as_i64().unwrap_or(0) != 0,
        serde_json::Value::String(text) => matches!(text.as_str(), "1" | "true" | "YES" | "yes"),
        _ => false,
    }
}

fn json_i64(value: &serde_json::Value) -> Option<i64> {
    value
        .as_i64()
        .or_else(|| value.as_str().and_then(|text| text.parse().ok()))
}

fn parse_hotkey_legacy(text: &str) -> Option<HotkeySnapshot> {
    if !text.contains('=') {
        return None;
    }
    let spotlight_body = find_id_dict(text, SPOTLIGHT_HOTKEY_ID);
    let spotlight_enabled = spotlight_body
        .as_deref()
        .and_then(flag_enabled)
        .unwrap_or(true);
    let spotlight_parameters = spotlight_body
        .as_deref()
        .and_then(parse_parameters)
        .unwrap_or(DEFAULT_SPOTLIGHT_PARAMETERS);
    let input_source_conflict = ["60", "61"].into_iter().any(|id| {
        find_id_dict(text, id).is_some_and(|body| {
            flag_enabled(&body).unwrap_or(false)
                && parse_parameters(&body).is_some_and(is_cmd_space)
        })
    });
    Some(HotkeySnapshot {
        spotlight_enabled,
        input_source_conflict,
        spotlight_parameters,
    })
}

fn is_cmd_space(parameters: [i64; 3]) -> bool {
    let [character, keycode, modifiers] = parameters;
    let space = keycode == 49 && matches!(character, 0 | 32 | 65535);
    let command = modifiers & (1 << 20) != 0;
    let other = modifiers & ((1 << 17) | (1 << 18) | (1 << 19)) != 0;
    space && command && !other
}

fn find_id_dict(text: &str, id: &str) -> Option<String> {
    let pattern = format!("{id} =");
    let bytes = text.as_bytes();
    let mut start = 0;
    while let Some(relative) = text[start..].find(&pattern) {
        let index = start + relative;
        let boundary_ok = index == 0 || !bytes[index - 1].is_ascii_digit();
        if boundary_ok {
            let after = text[index + pattern.len()..].trim_start();
            if let Some(body) = capture_braces(after) {
                return Some(body);
            }
        }
        start = index + pattern.len();
    }
    None
}

fn capture_braces(text: &str) -> Option<String> {
    let text = text.trim_start();
    if !text.starts_with('{') {
        return None;
    }
    let mut depth = 0;
    for (index, character) in text.char_indices() {
        match character {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(text[..=index].to_string());
                }
            }
            _ => {}
        }
    }
    None
}

fn flag_enabled(body: &str) -> Option<bool> {
    let index = body.find("enabled")?;
    let after = body[index + "enabled".len()..].trim_start();
    let after = after.strip_prefix('=')?.trim_start();
    if after.starts_with('1') || after.starts_with("true") {
        Some(true)
    } else if after.starts_with('0') || after.starts_with("false") {
        Some(false)
    } else {
        None
    }
}

fn parse_parameters(body: &str) -> Option<[i64; 3]> {
    let start = body.find('(')?;
    let end = start + body[start..].find(')')?;
    let numbers: Vec<i64> = body[start + 1..end]
        .split(|character: char| !character.is_ascii_digit() && character != '-')
        .filter(|token| !token.is_empty())
        .filter_map(|token| token.parse().ok())
        .collect();
    (numbers.len() >= 3).then_some([numbers[0], numbers[1], numbers[2]])
}

#[cfg(test)]
mod tests {
    use super::*;

    struct ScriptedCommands {
        calls: Mutex<Vec<Vec<String>>>,
        export_body: Mutex<String>,
    }

    impl ScriptedCommands {
        fn new(export_body: &str) -> Self {
            Self {
                calls: Mutex::new(Vec::new()),
                export_body: Mutex::new(export_body.to_string()),
            }
        }
    }

    impl HotkeyCommands for ScriptedCommands {
        fn output(&self, program: &str, args: &[&str]) -> anyhow::Result<String> {
            self.output_with_stdin(program, args, &[])
        }

        fn output_with_stdin(
            &self,
            program: &str,
            args: &[&str],
            _stdin: &[u8],
        ) -> anyhow::Result<String> {
            self.calls
                .lock()
                .expect("call log")
                .push(args.iter().map(|arg| (*arg).to_string()).collect());
            let name = Path::new(program)
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or(program);
            if name == "defaults" && args.first().copied() == Some("export") {
                return Ok(self.export_body.lock().expect("export body").clone());
            }
            if name == "defaults"
                && args.first().copied() == Some("write")
                && args.contains(&"-dict-add")
                && args.contains(&"64")
            {
                let mut body = self.export_body.lock().expect("export body");
                if args.iter().any(|arg| arg.contains("<false/>")) {
                    *body = body.replace(r#""64": {"enabled": true"#, r#""64": {"enabled": false"#);
                } else if args.iter().any(|arg| arg.contains("<true/>")) {
                    *body = body.replace(r#""64": {"enabled": false"#, r#""64": {"enabled": true"#);
                }
                return Ok(String::new());
            }
            if name == "defaults" || name == "plutil" || name == "activateSettings" {
                return Ok(String::new());
            }
            anyhow::bail!("unexpected command {program}")
        }

        fn is_live(&self) -> bool {
            false
        }

        fn recorded_calls(&self) -> Vec<Vec<String>> {
            self.calls.lock().expect("call log").clone()
        }
    }

    fn enabled_spotlight_json() -> String {
        r#"{
            "AppleSymbolicHotKeys": {
                "64": {"enabled": true, "value": {"type": "standard", "parameters": [65535, 49, 1048576]}},
                "60": {"enabled": true, "value": {"type": "standard", "parameters": [32, 49, 1048576]}},
                "61": {"enabled": true, "value": {"type": "standard", "parameters": [32, 49, 262144]}}
            }
        }"#
        .to_string()
    }

    #[test]
    fn defaults_to_alt_space_until_the_user_chooses() {
        let dir = tempfile::tempdir().expect("tempdir");
        let manager = HotkeySetupManager::load_or_default(dir.path());
        assert_eq!(manager.active_hotkey(), "Alt+Space");
        assert!(manager.state.needs_onboarding);
        assert_eq!(
            manager.state.strategy,
            HotkeyStrategy::Custom {
                shortcut: "Alt+Space".to_string()
            }
        );
        assert!(!manager.state.spotlight_disabled_by_spark);
    }

    #[test]
    fn custom_hotkey_persists_and_rejects_blank_shortcuts() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let mut manager = HotkeySetupManager::load_or_default(dir.path());
        assert!(manager.set_custom_hotkey("  ").is_err());
        let status = manager.set_custom_hotkey(" Alt+Shift+Space ")?;
        assert_eq!(status.active_hotkey, "Alt+Shift+Space");
        assert!(!status.needs_onboarding);
        assert_eq!(
            status.strategy,
            HotkeyStrategy::Custom {
                shortcut: "Alt+Shift+Space".to_string()
            }
        );
        manager.complete_onboarding()?;
        let reloaded = HotkeySetupManager::load_or_default(dir.path());
        assert_eq!(reloaded.active_hotkey(), "Alt+Shift+Space");
        assert!(!reloaded.state.needs_onboarding);
        Ok(())
    }

    #[test]
    fn corrupt_config_falls_back_to_the_default() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        std::fs::write(dir.path().join("hotkey.json"), "{not json")?;
        let manager = HotkeySetupManager::load_or_default(dir.path());
        assert_eq!(manager.active_hotkey(), "Alt+Space");
        assert!(manager.state.needs_onboarding);
        Ok(())
    }

    #[test]
    fn saved_replace_spotlight_strategy_is_preserved() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let saved = r#"{
            "active_hotkey": "Cmd+Space",
            "strategy": {"mode": "replace_spotlight"},
            "needs_onboarding": false,
            "spotlight_disabled_by_spark": true
        }"#;
        std::fs::write(dir.path().join("hotkey.json"), saved)?;
        let manager = HotkeySetupManager::load_or_default(dir.path());
        assert_eq!(manager.active_hotkey(), "Cmd+Space");
        assert_eq!(manager.state.strategy, HotkeyStrategy::ReplaceSpotlight);
        assert!(manager.state.spotlight_disabled_by_spark);
        Ok(())
    }

    #[test]
    fn disable_and_restore_record_commands_without_touching_the_live_system() -> anyhow::Result<()>
    {
        let dir = tempfile::tempdir()?;
        let scripted = ScriptedCommands::new(&enabled_spotlight_json());
        let mut manager = HotkeySetupManager::from_parts(dir.path(), Box::new(scripted));
        let disabled = manager.disable_macos_spotlight_hotkey()?;
        assert_eq!(disabled.strategy, HotkeyStrategy::ReplaceSpotlight);
        assert_eq!(disabled.active_hotkey, "Cmd+Space");
        assert!(disabled.spotlight_disabled_by_spark);
        assert!(!disabled.needs_onboarding);
        assert!(!disabled.macos_spotlight_enabled);
        assert!(disabled.input_source_conflict);
        assert!(
            disabled
                .guidance
                .contains("Spark disabled the macOS Spotlight shortcut")
        );
        assert!(disabled.guidance.contains("Input Sources"));

        let calls = manager.commands.recorded_calls();
        assert!(calls.iter().any(|args| {
            args.iter().any(|arg| arg == "-dict-add")
                && args.iter().any(|arg| arg == "64")
                && args.iter().any(|arg| {
                    arg.contains("<false/>") && arg.contains("<integer>1048576</integer>")
                })
        }));
        assert!(calls.iter().any(|args| args.len() == 1 && args[0] == "-u"));

        let restored = manager.restore_macos_spotlight_hotkey()?;
        assert_eq!(restored.active_hotkey, "Alt+Space");
        assert!(!restored.spotlight_disabled_by_spark);
        assert_eq!(
            restored.strategy,
            HotkeyStrategy::Custom {
                shortcut: "Alt+Space".to_string()
            }
        );
        let calls = manager.commands.recorded_calls();
        assert!(
            calls
                .iter()
                .any(|args| args.iter().any(|arg| arg.contains("<true/>")))
        );

        let reloaded = HotkeySetupManager::load_or_default(dir.path());
        assert_eq!(reloaded.active_hotkey(), "Alt+Space");
        assert!(!reloaded.state.spotlight_disabled_by_spark);
        Ok(())
    }

    #[test]
    fn parses_legacy_defaults_read_output() {
        let text = r#"
        {
            60 = {
                enabled = 1;
                value = {
                    parameters = (32, 49, 262144);
                    type = standard;
                };
            };
            61 = {
                enabled = 0;
                value = {
                    parameters = (65535, 49, 1048576);
                    type = standard;
                };
            };
            64 = {
                enabled = 0;
                value = {
                    parameters = (65535, 49, 1048576);
                    type = standard;
                };
            };
            164 = {
                enabled = 1;
            };
        }
        "#;
        let snapshot = parse_hotkey_document(text).expect("legacy snapshot");
        assert!(!snapshot.spotlight_enabled);
        assert!(!snapshot.input_source_conflict);
        assert_eq!(snapshot.spotlight_parameters, [65535, 49, 1048576]);
    }

    #[test]
    fn json_detects_disabled_spotlight_and_control_space_is_not_a_conflict() {
        let text = r#"{
            "64": {"enabled": 0, "value": {"parameters": [65535, 49, 1048576]}},
            "60": {"enabled": true, "value": {"parameters": [32, 49, 262144]}},
            "61": {"enabled": "1", "value": {"parameters": ["32", "49", "786432"]}}
        }"#;
        let snapshot = parse_hotkey_document(text).expect("json snapshot");
        assert!(!snapshot.spotlight_enabled);
        assert!(!snapshot.input_source_conflict);
    }

    #[test]
    fn missing_document_does_not_panic_on_live_inspect() {
        let dir = tempfile::tempdir().expect("tempdir");
        let manager = HotkeySetupManager::load_or_default(dir.path());
        let status = manager.inspect_status();
        assert_eq!(status.active_hotkey, "Alt+Space");
        assert!(status.needs_onboarding);
        assert!(!status.guidance.is_empty());
    }
}
