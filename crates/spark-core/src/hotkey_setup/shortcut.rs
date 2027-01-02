//! Cross-OS keyboard shortcut parsing, modifier alias normalization, and chord validation.

use anyhow::bail;

use super::guidance::HotkeyPlatform;

const MAX_SHORTCUT_BYTES: usize = 128;

/// Normalized modifier bitmask across macOS, Windows, and Linux.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct CanonicalModifiers(u8);

impl CanonicalModifiers {
    pub const NONE: Self = Self(0);
    pub const CTRL: Self = Self(1 << 0);
    pub const SHIFT: Self = Self(1 << 1);
    pub const ALT: Self = Self(1 << 2);
    pub const META: Self = Self(1 << 3);

    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    #[must_use]
    pub const fn contains(self, other: Self) -> bool {
        (self.0 & other.0) == other.0
    }

    #[must_use]
    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    fn insert(&mut self, other: Self) {
        self.0 |= other.0;
    }
}

/// Validated cross-OS shortcut chord resolved for a specific [`HotkeyPlatform`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ParsedShortcut {
    pub modifiers: CanonicalModifiers,
    pub key: &'static str,
    pub is_function_key: bool,
}

impl ParsedShortcut {
    /// Formats the chord using native platform modifier labels (`Cmd`, `Win`, `Super`).
    #[must_use]
    pub fn display_for(self, platform: HotkeyPlatform) -> String {
        let mut out = String::with_capacity(24);
        if self.modifiers.contains(CanonicalModifiers::META) {
            out.push_str(match platform {
                HotkeyPlatform::Macos => "Cmd+",
                HotkeyPlatform::Windows => "Win+",
                HotkeyPlatform::Linux { .. } => "Super+",
            });
        }
        if self.modifiers.contains(CanonicalModifiers::CTRL) {
            out.push_str("Ctrl+");
        }
        if self.modifiers.contains(CanonicalModifiers::ALT) {
            out.push_str("Alt+");
        }
        if self.modifiers.contains(CanonicalModifiers::SHIFT) {
            out.push_str("Shift+");
        }
        out.push_str(self.key);
        out
    }
}

enum ModifierAliasKind {
    CmdOrCtrl,
    Ctrl,
    Meta,
    Alt,
    Shift,
}

/// Normalizes cross-OS modifier prefixes (`Win`/`Windows` -> `Super`, `Opt` -> `Alt`,
/// `Ctl` -> `Ctrl`, and macOS glyphs `⌘`/`⌥`/`⌃`/`⇧`) for downstream `Shortcut::parse`.
#[must_use]
pub fn normalize_shortcut_tokens(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let mut parts: Vec<&str> = trimmed.split('+').map(str::trim).collect();
    if let Some((_, mods)) = parts.split_last_mut() {
        for token in mods {
            *token = normalize_modifier_token_for_draki(token);
        }
    }
    parts.join("+")
}

fn normalize_modifier_token_for_draki(token: &str) -> &str {
    if token.eq_ignore_ascii_case("win") || token.eq_ignore_ascii_case("windows") {
        "Super"
    } else if token.eq_ignore_ascii_case("opt") || token == "⌥" {
        "Alt"
    } else if token.eq_ignore_ascii_case("ctl") || token == "⌃" {
        "Ctrl"
    } else if token == "⌘" {
        "Cmd"
    } else if token == "⇧" {
        "Shift"
    } else {
        token
    }
}

/// Parses, validates, and trims inner whitespace around `+` for a global launcher shortcut.
///
/// Rejects empty strings, `> 128`-byte strings, control characters, empty `+` tokens,
/// duplicate/conflicting modifiers, modifier-only chords, unknown keys, and unmodified
/// non-function typing keys (`A`, `Space`, `Enter`, `Escape`, etc.).
pub fn validate_and_normalize_shortcut(
    raw: &str,
    platform: HotkeyPlatform,
) -> anyhow::Result<(String, ParsedShortcut)> {
    let parsed = parse_shortcut_chord(raw, platform)?;
    let cleaned = raw
        .trim()
        .split('+')
        .map(str::trim)
        .collect::<Vec<_>>()
        .join("+");
    Ok((cleaned, parsed))
}

/// Parses a shortcut chord for `platform` and enforces global-hotkey safety invariants.
pub fn parse_shortcut_chord(raw: &str, platform: HotkeyPlatform) -> anyhow::Result<ParsedShortcut> {
    if raw.chars().any(char::is_control) {
        bail!("shortcut must not contain control characters");
    }
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        bail!("shortcut must not be empty");
    }
    if trimmed.len() > MAX_SHORTCUT_BYTES {
        bail!("shortcut exceeds {MAX_SHORTCUT_BYTES} bytes");
    }

    let mut modifiers = CanonicalModifiers::NONE;
    let mut saw_cmd_or_ctrl = false;
    let mut saw_explicit_ctrl = false;
    let mut saw_explicit_meta = false;
    let mut key: Option<(&'static str, bool)> = None;

    for raw_token in trimmed.split('+') {
        let token = raw_token.trim();
        if token.is_empty() {
            bail!("invalid shortcut `{trimmed}`: empty token between `+` separators");
        }
        if let Some((bit, kind)) = classify_modifier_token(token, platform) {
            if key.is_some() {
                bail!("invalid shortcut `{trimmed}`: modifier `{token}` must precede main key");
            }
            let duplicate = match kind {
                ModifierAliasKind::CmdOrCtrl => {
                    saw_cmd_or_ctrl || saw_explicit_ctrl || saw_explicit_meta
                }
                ModifierAliasKind::Ctrl => saw_explicit_ctrl || saw_cmd_or_ctrl,
                ModifierAliasKind::Meta => saw_explicit_meta || saw_cmd_or_ctrl,
                ModifierAliasKind::Alt | ModifierAliasKind::Shift => modifiers.contains(bit),
            };
            if duplicate || modifiers.contains(bit) {
                bail!("invalid shortcut `{trimmed}`: duplicate or conflicting modifier `{token}`");
            }
            match kind {
                ModifierAliasKind::CmdOrCtrl => saw_cmd_or_ctrl = true,
                ModifierAliasKind::Ctrl => saw_explicit_ctrl = true,
                ModifierAliasKind::Meta => saw_explicit_meta = true,
                ModifierAliasKind::Alt | ModifierAliasKind::Shift => {}
            }
            modifiers.insert(bit);
            continue;
        }
        if let Some(parsed_key) = classify_main_key(token) {
            if key.is_some() {
                bail!("invalid shortcut `{trimmed}`: multiple main keys (`{token}`)");
            }
            key = Some(parsed_key);
            continue;
        }
        bail!("invalid shortcut `{trimmed}`: unrecognized modifier or key `{token}`");
    }

    let Some((canonical_key, is_fn)) = key else {
        bail!("invalid shortcut `{trimmed}`: missing non-modifier main key");
    };
    if modifiers.is_empty() && !is_fn {
        bail!(
            "invalid global shortcut `{trimmed}`: non-function key `{canonical_key}` requires at least one modifier"
        );
    }
    Ok(ParsedShortcut {
        modifiers,
        key: canonical_key,
        is_function_key: is_fn,
    })
}

fn classify_modifier_token(
    token: &str,
    platform: HotkeyPlatform,
) -> Option<(CanonicalModifiers, ModifierAliasKind)> {
    match token {
        "⌘" => return Some((CanonicalModifiers::META, ModifierAliasKind::Meta)),
        "⌥" => return Some((CanonicalModifiers::ALT, ModifierAliasKind::Alt)),
        "⌃" => return Some((CanonicalModifiers::CTRL, ModifierAliasKind::Ctrl)),
        "⇧" => return Some((CanonicalModifiers::SHIFT, ModifierAliasKind::Shift)),
        _ => {}
    }
    if !token.is_ascii() || token.len() > 20 {
        return None;
    }
    match token.to_ascii_uppercase().as_str() {
        "CMD" | "COMMAND" | "SUPER" | "META" | "WIN" | "WINDOWS" => {
            Some((CanonicalModifiers::META, ModifierAliasKind::Meta))
        }
        "CTRL" | "CONTROL" | "CTL" => Some((CanonicalModifiers::CTRL, ModifierAliasKind::Ctrl)),
        "ALT" | "OPTION" | "OPT" => Some((CanonicalModifiers::ALT, ModifierAliasKind::Alt)),
        "SHIFT" => Some((CanonicalModifiers::SHIFT, ModifierAliasKind::Shift)),
        "CMDORCTRL" | "COMMANDORCONTROL" | "CMDORCONTROL" | "COMMANDORCTRL" | "MOD" => {
            let resolved = match platform {
                HotkeyPlatform::Macos => CanonicalModifiers::META,
                HotkeyPlatform::Windows | HotkeyPlatform::Linux { .. } => CanonicalModifiers::CTRL,
            };
            Some((resolved, ModifierAliasKind::CmdOrCtrl))
        }
        _ => None,
    }
}

fn classify_main_key(token: &str) -> Option<(&'static str, bool)> {
    const LETTERS: [&str; 26] = [
        "A", "B", "C", "D", "E", "F", "G", "H", "I", "J", "K", "L", "M", "N", "O", "P", "Q", "R",
        "S", "T", "U", "V", "W", "X", "Y", "Z",
    ];
    const DIGITS: [&str; 10] = ["0", "1", "2", "3", "4", "5", "6", "7", "8", "9"];
    const FKEYS: [&str; 12] = [
        "F1", "F2", "F3", "F4", "F5", "F6", "F7", "F8", "F9", "F10", "F11", "F12",
    ];
    if !token.is_ascii() || token.is_empty() || token.len() > 16 {
        return None;
    }
    let upper = token.to_ascii_uppercase();
    let s = upper.as_str();
    if s.len() == 1 {
        let b = s.as_bytes()[0];
        if b.is_ascii_uppercase() {
            return Some((LETTERS[(b - b'A') as usize], false));
        }
        if b.is_ascii_digit() {
            return Some((DIGITS[(b - b'0') as usize], false));
        }
    }
    if let Some(letter) = s.strip_prefix("KEY")
        && letter.len() == 1
        && letter.as_bytes()[0].is_ascii_uppercase()
    {
        return Some((LETTERS[(letter.as_bytes()[0] - b'A') as usize], false));
    }
    if let Some(digit) = s.strip_prefix("DIGIT")
        && digit.len() == 1
        && digit.as_bytes()[0].is_ascii_digit()
    {
        return Some((DIGITS[(digit.as_bytes()[0] - b'0') as usize], false));
    }
    if let Some(&fk) = FKEYS.iter().find(|&&fk| fk == s) {
        return Some((fk, true));
    }
    let key = match s {
        "SPACE" => "Space",
        "ENTER" | "RETURN" => "Enter",
        "ESCAPE" | "ESC" => "Escape",
        "TAB" => "Tab",
        "BACKSPACE" => "Backspace",
        "DELETE" | "DEL" => "Delete",
        "HOME" => "Home",
        "END" => "End",
        "PAGEUP" | "PGUP" => "PageUp",
        "PAGEDOWN" | "PGDN" => "PageDown",
        "ARROWUP" | "UP" => "ArrowUp",
        "ARROWDOWN" | "DOWN" => "ArrowDown",
        "ARROWLEFT" | "LEFT" => "ArrowLeft",
        "ARROWRIGHT" | "RIGHT" => "ArrowRight",
        "/" | "SLASH" => "/",
        "," | "COMMA" => ",",
        "." | "PERIOD" => ".",
        "-" | "MINUS" => "-",
        "=" | "EQUAL" | "PLUS" => "=",
        "[" | "BRACKETLEFT" => "[",
        "]" | "BRACKETRIGHT" => "]",
        "\\" | "BACKSLASH" => "\\",
        ";" | "SEMICOLON" => ";",
        "'" | "QUOTE" => "'",
        "`" | "BACKQUOTE" | "GRAVE" => "`",
        _ => return None,
    };
    Some((key, false))
}
