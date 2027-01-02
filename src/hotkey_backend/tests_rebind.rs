use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use draki_plugin_global_hotkey::{
    ChannelHotkeyEventSource, HotkeyBackend, HotkeyError, HotkeyEvent, HotkeyEventSource,
    HotkeyListener, HotkeyPressState, RawHotkeyEvent, Shortcut,
};

use super::{PreemptingHotkeyBackend, SYNTHETIC_ID_BASE, Slot, parse_shortcut_compat};

/// Mirrors `global_hotkey::HotKey::id()` where each `(modifiers, key)` has a deterministic
/// native ID `< SYNTHETIC_ID_BASE` and duplicate OS registrations are rejected until unregistered.
struct DeterministicOsBackend {
    active: Mutex<HashMap<u32, Shortcut>>,
    tx: flume::Sender<RawHotkeyEvent>,
    rx: flume::Receiver<RawHotkeyEvent>,
}

impl DeterministicOsBackend {
    fn new() -> Self {
        let (tx, rx) = flume::bounded(32);
        Self {
            active: Mutex::new(HashMap::new()),
            tx,
            rx,
        }
    }

    fn id_for(shortcut: &Shortcut) -> u32 {
        let mut hasher = DefaultHasher::new();
        shortcut.to_string().hash(&mut hasher);
        ((hasher.finish() as u32) & 0x7FFF_FFFE).max(1)
    }

    fn active_count(&self) -> usize {
        self.active.lock().unwrap().len()
    }
}

impl HotkeyBackend for DeterministicOsBackend {
    fn register(&self, shortcut: &Shortcut) -> Result<u32, HotkeyError> {
        let id = Self::id_for(shortcut);
        let mut guard = self.active.lock().unwrap();
        if guard.contains_key(&id) {
            return Err(HotkeyError::RegistrationFailed {
                shortcut: shortcut.to_string(),
                message: "OS shortcut already registered".to_string(),
            });
        }
        guard.insert(id, *shortcut);
        Ok(id)
    }

    fn unregister(&self, native_id: u32) -> Result<(), HotkeyError> {
        let mut guard = self.active.lock().unwrap();
        if guard.remove(&native_id).is_some() {
            Ok(())
        } else {
            Err(HotkeyError::NotRegistered {
                id: native_id.to_string(),
            })
        }
    }

    fn event_source(&self) -> Box<dyn HotkeyEventSource> {
        Box::new(ChannelHotkeyEventSource::new(self.rx.clone()))
    }
}

#[test]
fn concurrent_rapid_rebinds_and_slot_swaps_never_leak_active_os_handles() {
    let os = Arc::new(DeterministicOsBackend::new());
    let dummy = Arc::new(draki_plugin_global_hotkey::DummyHotkeyListener);
    let backend = Arc::new(PreemptingHotkeyBackend::build(
        Arc::clone(&os) as _,
        false,
        false,
        dummy,
    ));

    let schedules: [&[(&str, &str)]; 4] = [
        &[
            ("toggle-launcher", "Alt+Space"),
            ("plugin:notes", "Ctrl+Shift+N"),
        ],
        &[
            ("toggle-launcher", "Ctrl+Shift+N"),
            ("plugin:notes", "Alt+Space"),
        ],
        &[
            ("toggle-launcher", "Win+Alt+Space"),
            ("toggle-launcher", "Ctrl+Space"),
            ("plugin:clipboard", "Alt+Shift+V"),
        ],
        &[("toggle-launcher", "⌘+⌥+Space")],
    ];

    let mut handles = Vec::new();
    for worker_idx in 0..4usize {
        let backend_cl = Arc::clone(&backend);
        handles.push(std::thread::spawn(move || {
            for step in 0..24usize {
                let spec = schedules[(worker_idx + step) % schedules.len()];
                let desired: Vec<(String, String)> = spec
                    .iter()
                    .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
                    .collect();
                let failures = backend_cl.sync_bindings(&desired);
                assert!(
                    failures.is_empty(),
                    "unexpected rebind conflict during concurrent swap: {failures:?}"
                );
            }
        }));
    }
    for h in handles {
        h.join().expect("rebind worker must not panic");
    }

    // Converge to a known two-shortcut state and assert zero leaked OS registrations or dead slots.
    let final_failures = backend.sync_bindings(&[
        ("toggle-launcher".into(), "Alt+Space".into()),
        ("plugin:notes".into(), "Ctrl+Shift+N".into()),
    ]);
    assert!(final_failures.is_empty());
    assert_eq!(os.active_count(), 2);
    assert_eq!(backend.registry.lock().unwrap().slots.len(), 2);

    // Disabling `plugin:notes` unregisters its OS handle and prunes the transient dynamic slot.
    assert!(
        backend
            .sync_bindings(&[("toggle-launcher".into(), "Alt+Space".into())])
            .is_empty()
    );
    assert_eq!(os.active_count(), 1);
    assert_eq!(backend.registry.lock().unwrap().slots.len(), 1);

    backend.unregister_all();
    assert_eq!(os.active_count(), 0);
}

#[test]
fn retired_boot_shortcut_events_are_dropped_while_cross_slot_reuse_routes_cleanly() {
    struct Collector(flume::Sender<String>);
    impl HotkeyListener for Collector {
        fn on_hotkey(&self, event: &HotkeyEvent) {
            let _ = self.0.send(event.id.clone());
        }
    }

    let os = Arc::new(DeterministicOsBackend::new());
    let (seen_tx, seen_rx) = flume::bounded(8);
    let backend = PreemptingHotkeyBackend::build(
        Arc::clone(&os) as _,
        false,
        false,
        Arc::new(Collector(seen_tx)),
    );

    let sc_alt = Shortcut::parse("Alt+Space").unwrap();
    let sc_ctrl = Shortcut::parse("Ctrl+Space").unwrap();
    let id_alt = DeterministicOsBackend::id_for(&sc_alt);
    let id_ctrl = DeterministicOsBackend::id_for(&sc_ctrl);

    backend.registry.lock().unwrap().slots.push(Slot {
        id: "toggle-launcher".into(),
        sc: sc_alt,
        boot: None,
        cur: None,
    });
    assert_eq!(backend.register(&sc_alt).unwrap(), id_alt);

    // Rebind `toggle-launcher` away from boot shortcut `Alt+Space` -> `Ctrl+Space`.
    assert!(
        backend
            .sync_bindings(&[("toggle-launcher".into(), "Ctrl+Space".into())])
            .is_empty()
    );

    let source = backend.event_source();
    let (stop_tx, stop_rx) = flume::bounded(1);
    let pump = std::thread::spawn(move || {
        let mut forwarded = Vec::new();
        while let Some(raw) = source.wait_event(&stop_rx) {
            forwarded.push(raw.native_id);
        }
        forwarded
    });

    // An in-flight stale `id_alt` event MUST be dropped rather than forwarded to GlobalHotkeyPlugin,
    // while `id_ctrl` dispatches dynamically to `Collector`.
    os.tx
        .send(RawHotkeyEvent {
            native_id: id_alt,
            state: HotkeyPressState::Pressed,
        })
        .unwrap();
    os.tx
        .send(RawHotkeyEvent {
            native_id: id_ctrl,
            state: HotkeyPressState::Pressed,
        })
        .unwrap();
    assert_eq!(
        seen_rx.recv_timeout(Duration::from_secs(2)).unwrap(),
        "toggle-launcher"
    );

    // Reusing `Alt+Space` (`id_alt`) on `plugin:notes` routes `id_alt` to `plugin:notes`
    // and `unregister(id_alt)` releases the active `plugin:notes` registration cleanly.
    assert!(
        backend
            .sync_bindings(&[
                ("toggle-launcher".into(), "Ctrl+Space".into()),
                ("plugin:notes".into(), "Alt+Space".into()),
            ])
            .is_empty()
    );
    os.tx
        .send(RawHotkeyEvent {
            native_id: id_alt,
            state: HotkeyPressState::Pressed,
        })
        .unwrap();
    assert_eq!(
        seen_rx.recv_timeout(Duration::from_secs(2)).unwrap(),
        "plugin:notes"
    );

    backend
        .unregister(id_alt)
        .expect("unregister active cross-slot id_alt");
    assert_eq!(os.active_count(), 1);

    // Rebinding `toggle-launcher` back to its original boot shortcut `Alt+Space` forwards `id_alt`.
    assert!(
        backend
            .sync_bindings(&[("toggle-launcher".into(), "Alt+Space".into())])
            .is_empty()
    );
    os.tx
        .send(RawHotkeyEvent {
            native_id: id_alt,
            state: HotkeyPressState::Pressed,
        })
        .unwrap();
    // Give pump a brief turn to forward `id_alt`, then stop and verify ONLY the restored boot event was forwarded.
    std::thread::sleep(Duration::from_millis(30));
    stop_tx.send(()).unwrap();
    let forwarded = pump.join().unwrap();
    assert_eq!(forwarded, vec![id_alt]);
}

#[test]
fn cross_os_aliases_synthetic_id_wrap_and_poison_recovery() {
    assert_eq!(
        parse_shortcut_compat("⌘ + ⌥ + Space").unwrap(),
        Shortcut::parse("Cmd+Alt+Space").unwrap()
    );
    assert_eq!(
        parse_shortcut_compat("⌃+⇧+PgUp").unwrap(),
        Shortcut::parse("Ctrl+Shift+PageUp").unwrap()
    );
    assert_eq!(
        parse_shortcut_compat("Opt+Ctl+Spacebar").unwrap(),
        Shortcut::parse("Alt+Ctrl+Space").unwrap()
    );
    assert_eq!(
        parse_shortcut_compat("Windows+Del").unwrap(),
        Shortcut::parse("Super+Delete").unwrap()
    );
    assert!(matches!(
        parse_shortcut_compat("   "),
        Err(HotkeyError::EmptyShortcut)
    ));

    // Verify synthetic ID wraparound stays strictly above SYNTHETIC_ID_BASE.
    let os = Arc::new(DeterministicOsBackend::new());
    let sc_a = Shortcut::parse("Ctrl+Space").unwrap();
    let sc_b = Shortcut::parse("Alt+Space").unwrap();
    let _ = os.register(&sc_a).unwrap();
    let _ = os.register(&sc_b).unwrap();

    let backend = PreemptingHotkeyBackend::with_inner(Arc::clone(&os) as _, false);
    backend
        .next_synth
        .store(u32::MAX, std::sync::atomic::Ordering::Relaxed);
    let first = backend.register(&sc_a).unwrap();
    let second = backend.register(&sc_b).unwrap();
    assert_eq!(first, u32::MAX);
    assert_eq!(second, SYNTHETIC_ID_BASE + 1);

    // Deliberately poison all mutexes and verify operations recover without panicking.
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _g1 = backend.registry.lock().unwrap();
        panic!("poison registry");
    }));
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _g2 = backend.preempted.lock().unwrap();
        panic!("poison preempted");
    }));
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _g3 = backend.rebind_lock.lock().unwrap();
        panic!("poison rebind_lock");
    }));
    assert!(backend.registry.is_poisoned());
    assert!(backend.preempted.is_poisoned());
    assert!(backend.rebind_lock.is_poisoned());

    assert!(
        backend
            .sync_bindings(&[("toggle-launcher".into(), "Ctrl+Shift+K".into())])
            .is_empty()
    );
    backend.unregister_all();
}
