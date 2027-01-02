use std::sync::{Arc, Mutex, OnceLock};

use draki_plugin_global_hotkey::{GlobalHotkeyPlugin, HotkeyError, HotkeyListener, Shortcut};
use spark_core::hotkey_setup::{
    HotkeyPlatform, format_registration_issue, normalize_shortcut_tokens,
};

use super::{PreemptingHotkeyBackend, Slot};

static GLOBAL_BACKEND: OnceLock<Mutex<Option<Arc<PreemptingHotkeyBackend>>>> = OnceLock::new();

fn backend_slot() -> &'static Mutex<Option<Arc<PreemptingHotkeyBackend>>> {
    GLOBAL_BACKEND.get_or_init(|| Mutex::new(None))
}

pub fn parse_shortcut_compat(raw: &str) -> Result<Shortcut, HotkeyError> {
    Ok(Shortcut::parse(&normalize_shortcut_tokens(raw))?)
}

pub(super) fn note_err(raw: &str, err: &dyn std::fmt::Display) -> String {
    format_registration_issue(HotkeyPlatform::current(), raw, &err.to_string())
}

pub fn install_global_backend(listener: Arc<dyn HotkeyListener>) -> Arc<PreemptingHotkeyBackend> {
    let backend = Arc::new(PreemptingHotkeyBackend::with_listener(listener));
    *backend_slot().lock().expect("backend") = Some(Arc::clone(&backend));
    backend
}

pub fn stage_boot_hotkey(
    backend: &PreemptingHotkeyBackend,
    plugin: &mut GlobalHotkeyPlugin,
    id: &str,
    raw: &str,
) {
    match parse_shortcut_compat(raw) {
        Ok(sc) => match plugin.register_shortcut(id, sc) {
            Ok(_) => backend.registry.lock().expect("reg").slots.push(Slot {
                id: id.into(),
                sc,
                boot: None,
                cur: None,
            }),
            Err(e) => backend
                .registry
                .lock()
                .expect("reg")
                .failures
                .push((id.into(), note_err(raw, &e))),
        },
        Err(e) => backend
            .registry
            .lock()
            .expect("reg")
            .failures
            .push((id.into(), note_err(raw, &e))),
    }
}

pub fn sync_live_hotkeys_from_runtime() -> Vec<(String, String)> {
    let Some(backend) = backend_slot().lock().expect("backend").clone() else {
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
    let backend = backend_slot().lock().expect("backend").clone()?;
    backend
        .registry
        .lock()
        .expect("reg")
        .failures
        .first()
        .map(|(_, message)| message.clone())
}

pub fn unregister_all_live() {
    let Some(backend) = backend_slot().lock().expect("backend").clone() else {
        return;
    };
    let mut ids = Vec::new();
    for slot in &mut backend.registry.lock().expect("reg").slots {
        if let Some(id) = slot.cur.take() {
            ids.push(id);
        }
    }
    for id in ids {
        let _ = backend.unregister_raw(id);
    }
}
