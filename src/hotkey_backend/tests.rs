use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use draki_plugin_global_hotkey::{
    ChannelHotkeyEventSource, HotkeyBackend, HotkeyError, HotkeyEvent, HotkeyEventSource,
    HotkeyListener, HotkeyPressState, RawHotkeyEvent, Shortcut,
};

use super::keycodes::{
    CG_FLAG_ALT, CG_FLAG_COMMAND, CG_FLAG_CONTROL, CG_FLAG_SHIFT, macos_virtual_keycode,
    match_preempted_shortcut, modifiers_match,
};
use super::{PreemptingHotkeyBackend, parse_shortcut_compat};

struct FailingBackend {
    fail_shortcut: Shortcut,
    next_id: AtomicU32,
    unregisters: AtomicUsize,
    unregistered_ids: Mutex<Vec<u32>>,
    tx: flume::Sender<RawHotkeyEvent>,
    rx: flume::Receiver<RawHotkeyEvent>,
}

impl FailingBackend {
    fn new(fail_shortcut: Shortcut) -> Self {
        let (tx, rx) = flume::bounded(8);
        Self {
            fail_shortcut,
            next_id: AtomicU32::new(42),
            unregisters: AtomicUsize::new(0),
            unregistered_ids: Mutex::new(Vec::new()),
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
        Ok(self.next_id.fetch_add(1, Ordering::SeqCst))
    }

    fn unregister(&self, native_id: u32) -> Result<(), HotkeyError> {
        self.unregisters.fetch_add(1, Ordering::Relaxed);
        self.unregistered_ids
            .lock()
            .expect("unregistered_ids")
            .push(native_id);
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

#[test]
fn non_macos_conflict_fails_cleanly_and_live_rebind_dispatches_new_shortcut() {
    struct Notify(flume::Sender<String>);
    impl HotkeyListener for Notify {
        fn on_hotkey(&self, ev: &HotkeyEvent) {
            let _ = self.0.send(ev.id.clone());
        }
    }

    assert_eq!(
        parse_shortcut_compat("Win+Alt+Space").expect("Win+Alt+Space"),
        Shortcut::parse("Super+Alt+Space").expect("Super+Alt+Space")
    );

    let conflict = Shortcut::parse("Alt+Space").expect("parse Alt+Space");
    let boot_sc = Shortcut::parse("Super+Alt+Space").expect("parse Super+Alt+Space");
    let inner = Arc::new(FailingBackend::new(conflict));
    inner.next_id.store(0x9000_0042, Ordering::SeqCst);
    let (seen_tx, seen_rx) = flume::bounded(4);
    let listener: Arc<dyn HotkeyListener> = Arc::new(Notify(seen_tx));
    let backend = PreemptingHotkeyBackend::build(Arc::clone(&inner) as _, false, false, listener);

    let err = backend
        .register(&conflict)
        .expect_err("non-macOS backend must surface registration failure instead of synthetic Ok");
    assert!(matches!(err, HotkeyError::RegistrationFailed { .. }));
    {
        let reg = backend.registry.lock().expect("reg");
        assert_eq!(reg.failures.len(), 1);
        assert_eq!(reg.failures[0].0, format!("adhoc:{conflict}"));
        assert!(reg.failures[0].1.contains("Registration issue:"));
        assert!(reg.failures[0].1.contains(&conflict.to_string()));
        assert!(reg.failures[0].1.contains("HotKey already registered"));
    }

    backend
        .registry
        .lock()
        .expect("reg")
        .slots
        .push(super::Slot {
            id: "toggle-launcher".into(),
            sc: boot_sc,
            boot: None,
            cur: None,
        });
    assert_eq!(
        backend.register(&boot_sc).expect("boot register"),
        0x9000_0042
    );

    let dup_failures = backend.sync_bindings(&[
        ("toggle-launcher".into(), "Win+Alt+Space".into()),
        ("plugin:clipboard".into(), "Super+Alt+Space".into()),
        ("plugin:ai".into(), "Not+A+Key".into()),
    ]);
    assert_eq!(dup_failures.len(), 2);
    assert_eq!(dup_failures[0].0, "plugin:ai");
    assert!(dup_failures[0].1.contains("Not+A+Key"));
    assert_eq!(dup_failures[1].0, "plugin:clipboard");
    assert!(
        dup_failures[1]
            .1
            .contains("already bound to toggle-launcher")
    );

    let source = backend.event_source();
    let (stop_tx, stop_rx) = flume::bounded(1);
    inner
        .tx
        .send(RawHotkeyEvent {
            native_id: 0x9000_0042,
            state: HotkeyPressState::Pressed,
        })
        .expect("send boot press");
    assert_eq!(
        source
            .wait_event(&stop_rx)
            .expect("boot pass-through")
            .native_id,
        0x9000_0042
    );
    assert!(
        seen_rx.try_recv().is_err(),
        "boot ID must not double-fire dynamic listener"
    );

    let failures = backend.sync_bindings(&[("toggle-launcher".into(), "Ctrl+Space".into())]);
    assert!(failures.is_empty());
    assert!(backend.registry.lock().expect("reg").failures.is_empty());
    assert_eq!(
        *inner.unregistered_ids.lock().expect("unregistered_ids"),
        vec![0x9000_0042]
    );

    let worker = std::thread::spawn(move || source.wait_event(&stop_rx));
    inner
        .tx
        .send(RawHotkeyEvent {
            native_id: 0x9000_0043,
            state: HotkeyPressState::Pressed,
        })
        .expect("send rebound press");
    assert_eq!(
        seen_rx
            .recv_timeout(std::time::Duration::from_secs(2))
            .expect("dynamic hotkey callback"),
        "toggle-launcher"
    );
    stop_tx.send(()).expect("stop");
    assert!(worker.join().expect("join").is_none());
}
