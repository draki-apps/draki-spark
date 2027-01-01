//! macOS virtual keycode and modifier flag matching for preempted shortcuts.
#![cfg_attr(not(any(target_os = "macos", test)), allow(dead_code))]

use draki_plugin_global_hotkey::{KeyCode, Shortcut, ShortcutModifiers};

pub(super) const CG_FLAG_SHIFT: u64 = 0x0002_0000;
pub(super) const CG_FLAG_CONTROL: u64 = 0x0004_0000;
pub(super) const CG_FLAG_ALT: u64 = 0x0008_0000;
pub(super) const CG_FLAG_COMMAND: u64 = 0x0010_0000;

const MODIFIER_MASK: u64 = CG_FLAG_SHIFT | CG_FLAG_CONTROL | CG_FLAG_ALT | CG_FLAG_COMMAND;

#[cfg_attr(not(any(target_os = "macos", test)), allow(dead_code))]
pub(super) fn match_preempted_shortcut(
    entries: &[(u32, Shortcut)],
    keycode: u16,
    cg_flags: u64,
) -> Option<u32> {
    entries.iter().find_map(|&(id, shortcut)| {
        let code_matches = macos_virtual_keycode(shortcut.key()) == keycode;
        let mods_matches = modifiers_match(cg_flags, shortcut.modifiers());
        (code_matches && mods_matches).then_some(id)
    })
}

#[cfg_attr(not(any(target_os = "macos", test)), allow(dead_code))]
pub(super) fn modifiers_match(cg_flags: u64, expected: ShortcutModifiers) -> bool {
    let mut wanted = 0u64;
    if expected.contains(ShortcutModifiers::SHIFT) {
        wanted |= CG_FLAG_SHIFT;
    }
    if expected.contains(ShortcutModifiers::CONTROL) {
        wanted |= CG_FLAG_CONTROL;
    }
    if expected.contains(ShortcutModifiers::ALT) {
        wanted |= CG_FLAG_ALT;
    }
    if expected.contains(ShortcutModifiers::META) {
        wanted |= CG_FLAG_COMMAND;
    }
    (cg_flags & MODIFIER_MASK) == wanted
}

/// Maps Draki [`KeyCode`] to Apple's `HIToolbox/Events.h` virtual keycodes (`kVK_*`).
#[cfg_attr(not(any(target_os = "macos", test)), allow(dead_code))]
pub(super) fn macos_virtual_keycode(key: KeyCode) -> u16 {
    match key {
        KeyCode::KeyA => 0x00,
        KeyCode::KeyS => 0x01,
        KeyCode::KeyD => 0x02,
        KeyCode::KeyF => 0x03,
        KeyCode::KeyH => 0x04,
        KeyCode::KeyG => 0x05,
        KeyCode::KeyZ => 0x06,
        KeyCode::KeyX => 0x07,
        KeyCode::KeyC => 0x08,
        KeyCode::KeyV => 0x09,
        KeyCode::KeyB => 0x0B,
        KeyCode::KeyQ => 0x0C,
        KeyCode::KeyW => 0x0D,
        KeyCode::KeyE => 0x0E,
        KeyCode::KeyR => 0x0F,
        KeyCode::KeyY => 0x10,
        KeyCode::KeyT => 0x11,
        KeyCode::Digit1 => 0x12,
        KeyCode::Digit2 => 0x13,
        KeyCode::Digit3 => 0x14,
        KeyCode::Digit4 => 0x15,
        KeyCode::Digit6 => 0x16,
        KeyCode::Digit5 => 0x17,
        KeyCode::Equal => 0x18,
        KeyCode::Digit9 => 0x19,
        KeyCode::Digit7 => 0x1A,
        KeyCode::Minus => 0x1B,
        KeyCode::Digit8 => 0x1C,
        KeyCode::Digit0 => 0x1D,
        KeyCode::BracketRight => 0x1E,
        KeyCode::KeyO => 0x1F,
        KeyCode::KeyU => 0x20,
        KeyCode::BracketLeft => 0x21,
        KeyCode::KeyI => 0x22,
        KeyCode::KeyP => 0x23,
        KeyCode::Enter => 0x24,
        KeyCode::KeyL => 0x25,
        KeyCode::KeyJ => 0x26,
        KeyCode::Quote => 0x27,
        KeyCode::KeyK => 0x28,
        KeyCode::Semicolon => 0x29,
        KeyCode::Backslash => 0x2A,
        KeyCode::Comma => 0x2B,
        KeyCode::Slash => 0x2C,
        KeyCode::KeyN => 0x2D,
        KeyCode::KeyM => 0x2E,
        KeyCode::Period => 0x2F,
        KeyCode::Tab => 0x30,
        KeyCode::Space => 0x31,
        KeyCode::Backquote => 0x32,
        KeyCode::Backspace => 0x33,
        KeyCode::Escape => 0x35,
        KeyCode::F1 => 0x7A,
        KeyCode::F2 => 0x78,
        KeyCode::F3 => 0x63,
        KeyCode::F4 => 0x76,
        KeyCode::F5 => 0x60,
        KeyCode::F6 => 0x61,
        KeyCode::F7 => 0x62,
        KeyCode::F8 => 0x64,
        KeyCode::F9 => 0x65,
        KeyCode::F10 => 0x6D,
        KeyCode::F11 => 0x67,
        KeyCode::F12 => 0x6F,
        KeyCode::Home => 0x73,
        KeyCode::PageUp => 0x74,
        KeyCode::Delete => 0x75,
        KeyCode::End => 0x77,
        KeyCode::PageDown => 0x79,
        KeyCode::ArrowLeft => 0x7B,
        KeyCode::ArrowRight => 0x7C,
        KeyCode::ArrowDown => 0x7D,
        KeyCode::ArrowUp => 0x7E,
    }
}
