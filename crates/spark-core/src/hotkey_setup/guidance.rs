use super::conflict::{OsConflictKind, detect_os_hotkey_conflict, is_macos_cmd_space_chord};
use super::document::HotkeySnapshot;
pub use super::shortcut::normalize_shortcut_tokens;

const ALERT_PREFIX: &str = "Registration issue:";

/// Host desktop platform used to tailor first-run and Settings hotkey guidance.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HotkeyPlatform {
    Macos,
    Windows,
    Linux { wayland: bool },
}

impl HotkeyPlatform {
    /// Detects the active desktop platform and Linux Wayland/X11 session type.
    #[must_use]
    pub fn current() -> Self {
        Self::detect(
            std::env::consts::OS,
            std::env::var("XDG_SESSION_TYPE").ok().as_deref(),
            std::env::var("WAYLAND_DISPLAY").ok().as_deref(),
        )
    }

    /// Pure platform classifier for deterministic cross-OS unit testing.
    #[must_use]
    pub fn detect(os: &str, xdg_session_type: Option<&str>, wayland_display: Option<&str>) -> Self {
        if os.eq_ignore_ascii_case("macos") {
            return Self::Macos;
        }
        if os.eq_ignore_ascii_case("windows") {
            return Self::Windows;
        }
        let wayland = xdg_session_type
            .is_some_and(|kind| kind.trim().eq_ignore_ascii_case("wayland"))
            || wayland_display.is_some_and(|disp| !disp.trim().is_empty());
        Self::Linux { wayland }
    }
}

/// Formats an OS-aware hotkey registration failure banner string for Settings → Hotkeys.
#[must_use]
pub fn format_registration_issue(platform: HotkeyPlatform, shortcut: &str, detail: &str) -> String {
    match platform {
        HotkeyPlatform::Linux { wayland: true } => format!(
            "{ALERT_PREFIX} Could not bind `{shortcut}` under Wayland ({detail}). Bind `spark` in Settings → Keyboard → View and Customize Shortcuts, or pick another shortcut."
        ),
        _ => format!(
            "{ALERT_PREFIX} Could not bind `{shortcut}` ({detail}). Choose a non-conflicting shortcut."
        ),
    }
}

pub(super) fn build_guidance(
    platform: HotkeyPlatform,
    active_hotkey: &str,
    needs_onboarding: bool,
    spotlight_disabled_by_spark: bool,
    snapshot: &HotkeySnapshot,
) -> String {
    match platform {
        HotkeyPlatform::Macos => macos_guidance(
            active_hotkey,
            needs_onboarding,
            spotlight_disabled_by_spark,
            snapshot,
        ),
        HotkeyPlatform::Windows => windows_guidance(active_hotkey, needs_onboarding),
        HotkeyPlatform::Linux { wayland } => {
            linux_guidance(active_hotkey, needs_onboarding, wayland)
        }
    }
}

fn macos_guidance(
    active_hotkey: &str,
    needs_onboarding: bool,
    spotlight_disabled_by_spark: bool,
    snapshot: &HotkeySnapshot,
) -> String {
    let mut parts = Vec::new();
    if needs_onboarding {
        parts.push(crate::i18n::t("settings.hotkeys.guidanceOnboarding"));
    }
    if snapshot.spotlight_enabled {
        parts.push(crate::i18n::t("settings.hotkeys.guidanceSpotlightEnabled"));
    } else if spotlight_disabled_by_spark {
        parts.push(crate::i18n::t("settings.hotkeys.guidanceDisabledBySpark"));
    } else {
        parts.push(crate::i18n::t("settings.hotkeys.guidanceSpotlightOff"));
    }
    if snapshot.input_source_conflict {
        parts.push(crate::i18n::t(
            "settings.hotkeys.guidanceInputSourceConflict",
        ));
    }
    if is_macos_cmd_space_chord(active_hotkey) && snapshot.spotlight_enabled {
        parts.push(crate::i18n::t(
            "settings.hotkeys.guidanceCmdSpaceOwnedBySpotlight",
        ));
    } else if let Some(conflict) = detect_os_hotkey_conflict(active_hotkey, HotkeyPlatform::Macos)
        && conflict.kind == OsConflictKind::MacosSystem
    {
        parts.push(format!("Conflict warning: {}", conflict.detail));
    }
    parts.push(crate::i18n::format(
        "settings.hotkeys.guidanceActiveHotkey",
        &[("hotkey", crate::i18n::FormatValue::from(active_hotkey))],
    ));
    parts.join(" ")
}

fn windows_guidance(active_hotkey: &str, needs_onboarding: bool) -> String {
    let mut base = if needs_onboarding {
        format!(
            "Windows: Choose Alt+Space, Ctrl+Space, or Win+Alt+Space to summon Spark anywhere (Alt+Space opens the window system menu only when Spark is closed). Spark active hotkey: {active_hotkey}."
        )
    } else {
        format!(
            "Windows global shortcut configured (presets: Alt+Space, Ctrl+Space, Win+Alt+Space). Spark active hotkey: {active_hotkey}."
        )
    };
    if let Some(conflict) = detect_os_hotkey_conflict(active_hotkey, HotkeyPlatform::Windows) {
        base.push(' ');
        base.push_str(&format!(
            "Conflict warning ({}): {}",
            conflict.owner, conflict.detail
        ));
    }
    base
}

fn linux_guidance(active_hotkey: &str, needs_onboarding: bool, wayland: bool) -> String {
    let mut base = if wayland {
        if needs_onboarding {
            format!(
                "Linux (GNOME Wayland): Wayland compositors isolate global key grabs. Bind `spark` in Settings → Keyboard → View and Customize Shortcuts, or pick an X11 fallback (Alt+Space, Ctrl+Space, Super+Alt+Space). Spark active hotkey: {active_hotkey}."
            )
        } else {
            format!(
                "Linux (GNOME Wayland): If direct capture is blocked by the compositor, bind `spark` in Settings → Keyboard → View and Customize Shortcuts. Spark active hotkey: {active_hotkey}."
            )
        }
    } else if needs_onboarding {
        format!(
            "Linux (X11): Direct X11 global shortcut capture is ready (Alt+Space, Ctrl+Space, Super+Alt+Space). On GNOME Wayland, use Settings → Keyboard → View and Customize Shortcuts. Spark active hotkey: {active_hotkey}."
        )
    } else {
        format!(
            "Linux (X11): Direct X11 shortcut capture is active (on GNOME Wayland, use Settings → Keyboard → View and Customize Shortcuts). Spark active hotkey: {active_hotkey}."
        )
    };
    if let Some(conflict) =
        detect_os_hotkey_conflict(active_hotkey, HotkeyPlatform::Linux { wayland })
    {
        base.push(' ');
        base.push_str(&format!(
            "Conflict warning ({}): {}",
            conflict.owner, conflict.detail
        ));
    }
    base
}
