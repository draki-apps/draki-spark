use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use draki_plugin_global_hotkey::{
    ChannelHotkeyEventSource, HotkeyBackend, HotkeyError, HotkeyEventSource, HotkeyPressState,
    RawHotkeyEvent, Shortcut,
};

use super::PreemptingHotkeyBackend;
use super::keycodes::{
    CG_FLAG_ALT, CG_FLAG_COMMAND, CG_FLAG_CONTROL, CG_FLAG_SHIFT, macos_virtual_keycode,
    match_preempted_shortcut, modifiers_match,
};

struct FailingBackend {
    fail_shortcut: Shortcut,
    unregisters: AtomicUsize,
    tx: flume::Sender<RawHotkeyEvent>,
    rx: flume::Receiver<RawHotkeyEvent>,
}

impl FailingBackend {
    fn new(fail_shortcut: Shortcut) -> Self {
        let (tx, rx) = flume::bounded(8);
        Self {
            fail_shortcut,
            unregisters: AtomicUsize::new(0),
            tx,
            rx,
        }
    }
}

impl HotkeyBackend for FailingBackend {
    fn register(&self, shortcut: &Shortcut) -> Result<u32, HotkeyError> {
        if *shortcut == self.fail_shortcut {
            return Err(HotkeyError::RegistrationFailed {
                shortcut: shortcut.to_string(),
                message: "HotKey already registered".to_string(),
            });
        }
        Ok(42)
    }

    fn unregister(&self, _native_id: u32) -> Result<(), HotkeyError> {
        self.unregisters.fetch_add(1, Ordering::Relaxed);
        Ok(())
    }

    fn event_source(&self) -> Box<dyn HotkeyEventSource> {
        Box::new(ChannelHotkeyEventSource::new(self.rx.clone()))
    }
}

#[test]
fn conflicting_hotkey_registers_synthetically_instead_of_aborting_boot() {
    let conflict = Shortcut::parse("Ctrl+Space").expect("parse Ctrl+Space");
    let free = Shortcut::parse("Alt+Space").expect("parse Alt+Space");
    let inner = Arc::new(FailingBackend::new(conflict));
    let backend = PreemptingHotkeyBackend::with_inner(Arc::clone(&inner) as _, false);

    let synth_id = backend
        .register(&conflict)
        .expect("conflicting shortcut must not fail boot");
    assert!(synth_id >= super::SYNTHETIC_ID_BASE);

    let native_id = backend.register(&free).expect("free shortcut");
    assert_eq!(native_id, 42);

    backend.unregister(synth_id).expect("unregister synthetic");
    assert_eq!(inner.unregisters.load(Ordering::Relaxed), 0);

    backend.unregister(native_id).expect("unregister native");
    assert_eq!(inner.unregisters.load(Ordering::Relaxed), 1);
}

#[test]
fn merged_event_source_delivers_native_and_preempted_events() {
    let conflict = Shortcut::parse("Ctrl+Space").expect("parse Ctrl+Space");
    let inner = Arc::new(FailingBackend::new(conflict));
    let backend = PreemptingHotkeyBackend::with_inner(Arc::clone(&inner) as _, false);
    let synth_id = backend.register(&conflict).expect("synthetic id");
    let source = backend.event_source();
    let (stop_tx, stop_rx) = flume::bounded(1);

    backend
        .preempt_tx
        .send(RawHotkeyEvent {
            native_id: synth_id,
            state: HotkeyPressState::Pressed,
        })
        .expect("send preempted");
    let ev1 = source.wait_event(&stop_rx).expect("preempted event");
    assert_eq!(ev1.native_id, synth_id);

    inner
        .tx
        .send(RawHotkeyEvent {
            native_id: 42,
            state: HotkeyPressState::Pressed,
        })
        .expect("send native");
    let ev2 = source.wait_event(&stop_rx).expect("native event");
    assert_eq!(ev2.native_id, 42);

    stop_tx.send(()).expect("stop");
    assert!(source.wait_event(&stop_rx).is_none());
}

#[test]
fn macos_keycode_and_modifier_matching_handles_ctrl_and_cmd_space() {
    let ctrl_space = Shortcut::parse("Ctrl+Space").expect("parse");
    let cmd_space = Shortcut::parse("Cmd+Space").expect("parse");
    let entries = vec![(101, ctrl_space), (102, cmd_space)];

    assert_eq!(macos_virtual_keycode(ctrl_space.key()), 0x31);
    assert!(modifiers_match(
        CG_FLAG_CONTROL | 0x0001_0000, // ignore Caps Lock
        ctrl_space.modifiers(),
    ));
    assert!(!modifiers_match(
        CG_FLAG_CONTROL | CG_FLAG_SHIFT,
        ctrl_space.modifiers(),
    ));
    assert_eq!(
        match_preempted_shortcut(&entries, 0x31, CG_FLAG_CONTROL),
        Some(101)
    );
    assert_eq!(
        match_preempted_shortcut(&entries, 0x31, CG_FLAG_COMMAND),
        Some(102)
    );
    assert_eq!(match_preempted_shortcut(&entries, 0x31, CG_FLAG_ALT), None);
}
