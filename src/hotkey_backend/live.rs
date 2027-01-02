use std::sync::{Arc, Mutex, OnceLock};

use draki_plugin_global_hotkey::{GlobalHotkeyPlugin, HotkeyError, HotkeyListener, Shortcut};
use spark_core::hotkey_setup::{
    HotkeyPlatform, format_registration_issue, normalize_shortcut_tokens,
};

use super::{PreemptingHotkeyBackend, Slot, lock_poison_safe};

static GLOBAL_BACKEND: OnceLock<Mutex<Option<Arc<PreemptingHotkeyBackend>>>> = OnceLock::new();

fn backend_slot() -> &'static Mutex<Option<Arc<PreemptingHotkeyBackend>>> {
    GLOBAL_BACKEND.get_or_init(|| Mutex::new(None))
}

/// Normalizes cross-OS modifier and key aliases (including Windows `Win+`, macOS glyph
/// shorthands `⌘`/`⌥`/`⌃`/`⇧`, `Opt`/`Ctl`, and `PgUp`/`PgDn`/`Del`/`Spacebar`) before parsing.
pub fn parse_shortcut_compat(raw: &str) -> Result<Shortcut, HotkeyError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(HotkeyError::EmptyShortcut);
    }
    let normalized = normalize_cross_os_shortcut(trimmed);
    Shortcut::parse(&normalized).map_err(|err| match err {
        draki_plugin_global_hotkey::ShortcutParseError::EmptyShortcut => HotkeyError::EmptyShortcut,
        draki_plugin_global_hotkey::ShortcutParseError::InvalidShortcut { reason, .. } => {
            HotkeyError::InvalidShortcut {
                input: raw.to_string(),
                reason,
            }
        }
    })
}

fn normalize_cross_os_shortcut(raw: &str) -> String {
    let pre = normalize_shortcut_tokens(raw);
    let mut tokens: Vec<&str> = pre.split('+').map(str::trim).collect();
    let len = tokens.len();
    for (idx, token) in tokens.iter_mut().enumerate() {
        let is_last = idx + 1 == len;
        if !is_last {
            *token = match *token {
                "⌘" => "Cmd",
                "⌥" => "Alt",
                "⌃" => "Ctrl",
                "⇧" => "Shift",
                t if t.eq_ignore_ascii_case("opt") => "Alt",
                t if t.eq_ignore_ascii_case("ctl") => "Ctrl",
                other => other,
            };
        } else {
            *token = match *token {
                "␣" => "Space",
                "↵" | "↩" => "Enter",
                "⎋" => "Escape",
                "⇥" => "Tab",
                "⌫" => "Backspace",
                "⌦" => "Delete",
                t if t.eq_ignore_ascii_case("spacebar") => "Space",
                t if t.eq_ignore_ascii_case("pgup") => "PageUp",
                t if t.eq_ignore_ascii_case("pgdn") => "PageDown",
                t if t.eq_ignore_ascii_case("del") => "Delete",
                other => other,
            };
        }
    }
    tokens.join("+")
}

pub(super) fn note_err(raw: &str, err: &dyn std::fmt::Display) -> String {
    format_registration_issue(HotkeyPlatform::current(), raw, &err.to_string())
}

pub fn install_global_backend(listener: Arc<dyn HotkeyListener>) -> Arc<PreemptingHotkeyBackend> {
    let backend = Arc::new(PreemptingHotkeyBackend::with_listener(listener));
    *lock_poison_safe(backend_slot()) = Some(Arc::clone(&backend));
    backend
}

pub fn stage_boot_hotkey(
    backend: &PreemptingHotkeyBackend,
    plugin: &mut GlobalHotkeyPlugin,
    id: &str,
    raw: &str,
) {
    let trimmed_id = id.trim();
    if trimmed_id.is_empty() {
        return;
    }
    match parse_shortcut_compat(raw) {
        Ok(sc) => match plugin.register_shortcut(trimmed_id, sc) {
            Ok(_) => lock_poison_safe(&backend.registry).slots.push(Slot {
                id: trimmed_id.into(),
                sc,
                boot: None,
                cur: None,
            }),
            Err(e) => lock_poison_safe(&backend.registry)
                .failures
                .push((trimmed_id.into(), note_err(raw, &e))),
        },
        Err(e) => lock_poison_safe(&backend.registry)
            .failures
            .push((trimmed_id.into(), note_err(raw, &e))),
    }
}

pub fn sync_live_hotkeys_from_runtime() -> Vec<(String, String)> {
    let Some(backend) = lock_poison_safe(backend_slot()).clone() else {
        return Vec::new();
    };
    let active = crate::runtime_bridge::current_hotkey_view().active_hotkey;
    let mut desired = vec![(crate::TOGGLE_HOTKEY_ID.into(), active)];
    for binding in crate::runtime_bridge::enabled_plugin_hotkeys() {
        desired.push((format!("plugin:{}", binding.plugin_id), binding.shortcut));
    }
    backend.sync_bindings(&desired)
}

pub fn active_registration_alert() -> Option<String> {
    let backend = lock_poison_safe(backend_slot()).clone()?;
    let reg = lock_poison_safe(&backend.registry);
    reg.failures.first().map(|(_, message)| message.clone())
}

pub fn unregister_all_live() {
    let Some(backend) = lock_poison_safe(backend_slot()).clone() else {
        return;
    };
    backend.unregister_all();
}
