use std::path::Path;
use std::sync::Mutex;

use super::super::commands::HotkeyCommands;
use super::super::guidance::{
    HotkeyPlatform, format_registration_issue, normalize_shortcut_tokens,
};
use super::{HotkeySetupManager, HotkeyStrategy};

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
fn disable_and_restore_record_commands_without_touching_the_live_system() -> anyhow::Result<()> {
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
            && args
                .iter()
                .any(|arg| arg.contains("<false/>") && arg.contains("<integer>1048576</integer>"))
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
fn missing_document_does_not_panic_on_live_inspect() {
    let dir = tempfile::tempdir().expect("tempdir");
    let manager = HotkeySetupManager::load_or_default(dir.path());
    let status = manager.inspect_status();
    assert_eq!(status.active_hotkey, "Alt+Space");
    assert!(status.needs_onboarding);
    assert!(!status.guidance.is_empty());
}

#[test]
fn platform_guidance_branches_cleanly_without_macos_leakage_on_windows_and_linux()
-> anyhow::Result<()> {
    assert_eq!(
        HotkeyPlatform::detect("macos", None, None),
        HotkeyPlatform::Macos
    );
    assert_eq!(
        HotkeyPlatform::detect("windows", None, None),
        HotkeyPlatform::Windows
    );
    assert_eq!(
        HotkeyPlatform::detect("linux", Some(" WAYLAND "), None),
        HotkeyPlatform::Linux { wayland: true }
    );
    assert_eq!(
        HotkeyPlatform::detect("linux", Some("x11"), Some("wayland-0")),
        HotkeyPlatform::Linux { wayland: true }
    );
    assert_eq!(
        HotkeyPlatform::detect("linux", Some("x11"), Some("   ")),
        HotkeyPlatform::Linux { wayland: false }
    );

    assert_eq!(
        normalize_shortcut_tokens(" win + alt + space "),
        "Super+alt+space"
    );
    assert_eq!(
        normalize_shortcut_tokens("Windows+Shift+K"),
        "Super+Shift+K"
    );
    assert_eq!(normalize_shortcut_tokens("Ctrl+Win"), "Ctrl+Win");

    let wayland_issue = format_registration_issue(
        HotkeyPlatform::Linux { wayland: true },
        "Alt+Space",
        "compositor denied grab",
    );
    assert!(wayland_issue.starts_with("Registration issue:"));
    assert!(wayland_issue.contains("Wayland"));
    assert!(wayland_issue.contains("Settings → Keyboard → View and Customize Shortcuts"));
    let win_issue = format_registration_issue(HotkeyPlatform::Windows, "Alt+Space", "taken");
    assert!(win_issue.contains("Choose a non-conflicting shortcut."));
    assert!(!win_issue.contains("Wayland"));

    let dir = tempfile::tempdir()?;
    let scripted = ScriptedCommands::new(&enabled_spotlight_json());
    let mut win_mgr = HotkeySetupManager::from_parts_for_platform(
        dir.path(),
        HotkeyPlatform::Windows,
        Box::new(scripted),
    );
    let win_guidance = win_mgr.guidance();
    assert!(win_guidance.contains("Windows") && win_guidance.contains("Win+Alt+Space"));
    assert!(!win_guidance.contains("Spotlight") && !win_guidance.contains("Cmd"));

    let disable_err = win_mgr.disable_macos_spotlight_hotkey().unwrap_err();
    assert!(disable_err.to_string().contains("only be changed on macOS"));
    let restore_err = win_mgr.restore_macos_spotlight_hotkey().unwrap_err();
    assert!(restore_err.to_string().contains("only be changed on macOS"));
    assert!(win_mgr.commands.recorded_calls().is_empty());
    assert_eq!(win_mgr.active_hotkey(), "Alt+Space");

    let win_dismissed = win_mgr.dismiss_onboarding()?;
    assert!(!win_dismissed.needs_onboarding);
    assert!(
        win_dismissed
            .guidance
            .contains("Windows global shortcut configured")
    );
    assert!(!win_dismissed.guidance.contains("Spotlight"));

    let reloaded = HotkeySetupManager::load_for_platform(dir.path(), HotkeyPlatform::Windows);
    assert!(!reloaded.inspect_status().needs_onboarding);

    for (wayland, expected_tag) in [(true, "Linux (GNOME Wayland)"), (false, "Linux (X11)")] {
        let linux_dir = tempfile::tempdir()?;
        let mut mgr = HotkeySetupManager::from_parts_for_platform(
            linux_dir.path(),
            HotkeyPlatform::Linux { wayland },
            Box::new(ScriptedCommands::new("")),
        );
        let onboard = mgr.guidance();
        assert!(onboard.contains(expected_tag));
        assert!(onboard.contains("Settings → Keyboard → View and Customize Shortcuts"));
        assert!(!onboard.contains("Spotlight") && !onboard.contains("Cmd"));
        let after = mgr.dismiss_onboarding()?;
        assert!(!after.needs_onboarding);
        assert!(after.guidance.contains(expected_tag));
        assert!(!after.guidance.contains("Spotlight") && !after.guidance.contains("Cmd"));
    }
    Ok(())
}
