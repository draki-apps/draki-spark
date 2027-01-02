//! Cross-OS global hotkey conflict detection (macOS Spotlight & WindowServer,
//! Windows Kernel & Explorer `Win+*` shortcuts, and Linux GNOME/KDE compositors).

use super::guidance::HotkeyPlatform;
use super::shortcut::{CanonicalModifiers, parse_shortcut_chord};

/// Category of OS or Desktop Environment global shortcut reservation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OsConflictKind {
    MacosSpotlight,
    MacosSystem,
    WindowsKernelLocked,
    WindowsExplorerReserved,
    LinuxDesktopReserved,
}

/// Details of a detected OS / Desktop Environment shortcut conflict.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OsHotkeyConflict {
    pub kind: OsConflictKind,
    pub owner: &'static str,
    pub detail: &'static str,
}

pub(super) fn is_macos_cmd_space_chord(raw: &str) -> bool {
    parse_shortcut_chord(raw, HotkeyPlatform::Macos)
        .is_ok_and(|p| p.modifiers == CanonicalModifiers::META && p.key == "Space")
}

/// Detects known OS or Desktop Environment global shortcut reservations across macOS, Windows, and Linux.
#[must_use]
pub fn detect_os_hotkey_conflict(raw: &str, platform: HotkeyPlatform) -> Option<OsHotkeyConflict> {
    let parsed = parse_shortcut_chord(raw, platform).ok()?;
    let m = parsed.modifiers;
    let k = parsed.key;
    let meta = CanonicalModifiers::META;
    let ctrl = CanonicalModifiers::CTRL;
    let alt = CanonicalModifiers::ALT;
    let shift = CanonicalModifiers::SHIFT;

    match platform {
        HotkeyPlatform::Macos => {
            if m == meta && k == "Space" {
                return Some(OsHotkeyConflict {
                    kind: OsConflictKind::MacosSpotlight,
                    owner: "macOS Spotlight",
                    detail: "Cmd+Space is owned by macOS Spotlight unless Spotlight symbolic hotkey 64 is disabled.",
                });
            }
            if (m == meta && matches!(k, "Tab" | "Q" | "H" | "M"))
                || (m == ctrl.union(meta) && k == "Q")
                || (m == meta.union(alt) && k == "Escape")
                || (m == meta.union(shift) && matches!(k, "3" | "4" | "5"))
            {
                return Some(OsHotkeyConflict {
                    kind: OsConflictKind::MacosSystem,
                    owner: "macOS WindowServer",
                    detail: "Reserved by macOS system window/session management.",
                });
            }
            None
        }
        HotkeyPlatform::Windows => {
            if (m == meta && k == "L") || (m == ctrl.union(alt) && k == "Delete") {
                return Some(OsHotkeyConflict {
                    kind: OsConflictKind::WindowsKernelLocked,
                    owner: "Windows Session Kernel",
                    detail: "Locked by the Windows kernel and cannot be intercepted via RegisterHotKey.",
                });
            }
            let bare_win_shell = m == meta
                && matches!(
                    k,
                    "Space"
                        | "R"
                        | "E"
                        | "D"
                        | "V"
                        | "S"
                        | "Q"
                        | "Tab"
                        | "X"
                        | "I"
                        | "A"
                        | "N"
                        | "P"
                        | "K"
                        | "G"
                        | "."
                        | ";"
                        | "ArrowUp"
                        | "ArrowDown"
                        | "ArrowLeft"
                        | "ArrowRight"
                        | "0"
                        | "1"
                        | "2"
                        | "3"
                        | "4"
                        | "5"
                        | "6"
                        | "7"
                        | "8"
                        | "9"
                );
            let win_combo_shell = (m == meta.union(shift) && k == "S")
                || (m == alt && matches!(k, "Tab" | "F4"))
                || (m == ctrl.union(shift) && k == "Escape");
            if bare_win_shell || win_combo_shell {
                return Some(OsHotkeyConflict {
                    kind: OsConflictKind::WindowsExplorerReserved,
                    owner: "Windows Explorer Shell",
                    detail: "Reserved by Windows Explorer shell shortcuts; prefer Alt+Space, Ctrl+Space, or Win+Alt+Space.",
                });
            }
            None
        }
        HotkeyPlatform::Linux { .. } => {
            let super_de = m == meta
                && matches!(
                    k,
                    "Space"
                        | "L"
                        | "A"
                        | "V"
                        | "D"
                        | "Tab"
                        | "ArrowUp"
                        | "ArrowDown"
                        | "ArrowLeft"
                        | "ArrowRight"
                );
            let alt_or_ctrl_de = (m == alt && matches!(k, "F1" | "F2" | "F4" | "Tab"))
                || (m == ctrl.union(alt) && matches!(k, "Delete" | "L" | "T" | "D"));
            if super_de || alt_or_ctrl_de {
                return Some(OsHotkeyConflict {
                    kind: OsConflictKind::LinuxDesktopReserved,
                    owner: "Linux Desktop Compositor (GNOME / KDE)",
                    detail: "Reserved by default GNOME/KDE desktop shortcuts; prefer Alt+Space, Ctrl+Space, or Super+Alt+Space.",
                });
            }
            None
        }
    }
}
