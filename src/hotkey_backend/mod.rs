//! OS-aware global hotkey backend with macOS preemption, non-macOS failure
//! reporting, and live runtime re-registration.

mod keycodes;
mod live;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(test)]
mod tests;

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

use draki_plugin_global_hotkey::{
    HotkeyBackend, HotkeyError, HotkeyEvent, HotkeyEventSource, HotkeyListener,
    MockIoHotkeyBackend, NativeHotkeyBackend, RawHotkeyEvent, Shortcut,
};
use draki_runtime::{EngineKind, TargetPlatform};

use live::note_err;
pub use live::{
    active_registration_alert, install_global_backend, parse_shortcut_compat, stage_boot_hotkey,
    sync_live_hotkeys_from_runtime, unregister_all_live,
};

const SYNTHETIC_ID_BASE: u32 = 0x8000_0000;
const CHANNEL_CAPACITY: usize = 64;

pub(super) struct Slot {
    pub(super) id: String,
    pub(super) sc: Shortcut,
    pub(super) boot: Option<u32>,
    pub(super) cur: Option<u32>,
}

#[derive(Default)]
pub(super) struct LiveRegistry {
    pub(super) slots: Vec<Slot>,
    pub(super) failures: Vec<(String, String)>,
}

pub struct PreemptingHotkeyBackend {
    inner: Arc<dyn HotkeyBackend>,
    allow_preempt: bool,
    listener: Arc<dyn HotkeyListener>,
    next_synth: AtomicU32,
    #[cfg_attr(not(any(target_os = "macos", test)), allow(dead_code))]
    preempt_tx: flume::Sender<RawHotkeyEvent>,
    preempt_rx: flume::Receiver<RawHotkeyEvent>,
    preempted: Arc<Mutex<Vec<(u32, Shortcut)>>>,
    pub(super) registry: Arc<Mutex<LiveRegistry>>,
    #[cfg(target_os = "macos")]
    tap: Mutex<Option<macos::EventTapGuard>>,
    #[cfg(target_os = "macos")]
    install_tap: bool,
}

impl PreemptingHotkeyBackend {
    pub fn with_listener(listener: Arc<dyn HotkeyListener>) -> Self {
        if let Some(hub) = draki_runtime::mock_io::global_hub() {
            let mock = Arc::new(MockIoHotkeyBackend::new(hub));
            return Self::build(mock, false, false, listener);
        }
        let native = Arc::new(NativeHotkeyBackend::new());
        Self::build(native, cfg!(target_os = "macos"), true, listener)
    }

    #[cfg(test)]
    pub(crate) fn with_inner(inner: Arc<dyn HotkeyBackend>, install_tap: bool) -> Self {
        let dummy = Arc::new(draki_plugin_global_hotkey::DummyHotkeyListener);
        Self::build(inner, true, install_tap, dummy)
    }

    pub(super) fn build(
        inner: Arc<dyn HotkeyBackend>,
        allow_preempt: bool,
        install_tap: bool,
        listener: Arc<dyn HotkeyListener>,
    ) -> Self {
        let (preempt_tx, preempt_rx) = flume::bounded(CHANNEL_CAPACITY);
        #[cfg(not(target_os = "macos"))]
        let _ = install_tap;
        Self {
            inner,
            allow_preempt,
            listener,
            next_synth: AtomicU32::new(SYNTHETIC_ID_BASE + 1),
            preempt_tx,
            preempt_rx,
            preempted: Arc::new(Mutex::new(Vec::new())),
            registry: Arc::new(Mutex::new(LiveRegistry::default())),
            #[cfg(target_os = "macos")]
            tap: Mutex::new(None),
            #[cfg(target_os = "macos")]
            install_tap,
        }
    }

    pub fn sync_bindings(&self, desired: &[(String, String)]) -> Vec<(String, String)> {
        let mut parsed = Vec::with_capacity(desired.len());
        let mut failures = Vec::new();
        for (id, raw) in desired {
            match parse_shortcut_compat(raw) {
                Ok(sc) => parsed.push((id.clone(), raw.clone(), sc)),
                Err(e) => failures.push((id.clone(), note_err(raw, &e))),
            }
        }
        let mut stale = Vec::new();
        for s in &mut self.registry.lock().expect("reg").slots {
            if !parsed.iter().any(|(i, _, c)| i == &s.id && *c == s.sc)
                && let Some(old) = s.cur.take()
            {
                stale.push(old);
            }
        }
        for old in stale {
            let _ = self.unregister_raw(old);
        }
        for (id, raw, sc) in parsed {
            let (mut on, mut dup) = (false, None);
            for s in &self.registry.lock().expect("reg").slots {
                if s.cur.is_some() && s.sc == sc {
                    if s.id == id {
                        on = true;
                    } else {
                        dup = Some(s.id.clone());
                    }
                }
            }
            if on {
                continue;
            }
            if let Some(owner) = dup {
                failures.push((id, note_err(&raw, &format!("already bound to {owner}"))));
                continue;
            }
            let cur = match self.register_raw(&sc) {
                Ok(nid) => Some(nid),
                Err(e) => {
                    failures.push((id.clone(), note_err(&raw, &e)));
                    None
                }
            };
            let mut reg = self.registry.lock().expect("reg");
            if let Some(slot) = reg.slots.iter_mut().find(|s| s.id == id) {
                slot.sc = sc;
                slot.cur = cur;
            } else {
                reg.slots.push(Slot {
                    id,
                    sc,
                    boot: None,
                    cur,
                });
            }
        }
        self.registry
            .lock()
            .expect("reg")
            .failures
            .clone_from(&failures);
        failures
    }

    fn register_raw(&self, sc: &Shortcut) -> Result<u32, HotkeyError> {
        match self.inner.register(sc) {
            Ok(id) => Ok(id),
            Err(err) if !self.allow_preempt => Err(err),
            Err(_) => {
                let synth = self.next_synth.fetch_add(1, Ordering::Relaxed);
                {
                    let mut list = self.preempted.lock().expect("preempted");
                    list.retain(|(_, cur)| cur != sc);
                    list.push((synth, *sc));
                }
                #[cfg(target_os = "macos")]
                if self.install_tap {
                    let mut guard = self.tap.lock().expect("tap");
                    let shared = Arc::clone(&self.preempted);
                    if guard.is_none()
                        && let Some(t) =
                            macos::EventTapGuard::start(shared, self.preempt_tx.clone())
                    {
                        eprintln!("spark: preempted `{sc}` via {} tap", t.mode_label());
                        *guard = Some(t);
                    }
                }
                Ok(synth)
            }
        }
    }

    pub(super) fn unregister_raw(&self, id: u32) -> Result<(), HotkeyError> {
        let (was_preempted, is_empty) = {
            let mut list = self.preempted.lock().expect("preempted");
            let before = list.len();
            list.retain(|(cur, _)| *cur != id);
            (list.len() != before, list.is_empty())
        };
        if was_preempted {
            #[cfg(target_os = "macos")]
            if is_empty {
                *self.tap.lock().expect("tap") = None;
            }
            #[cfg(not(target_os = "macos"))]
            let _ = is_empty;
            return Ok(());
        }
        self.inner.unregister(id)
    }
}

impl HotkeyBackend for PreemptingHotkeyBackend {
    fn register(&self, sc: &Shortcut) -> Result<u32, HotkeyError> {
        let res = self.register_raw(sc);
        let nid = res.as_ref().ok().copied();
        let mut reg = self.registry.lock().expect("reg");
        if let Some(s) = reg
            .slots
            .iter_mut()
            .find(|s| s.boot.is_none() && s.cur.is_none() && s.sc == *sc)
        {
            s.boot = nid;
            s.cur = nid;
            let id = s.id.clone();
            reg.failures.retain(|(slot, _)| slot != &id);
            if let Err(e) = &res {
                reg.failures.push((id, note_err(&sc.to_string(), e)));
            }
        } else if let Err(e) = &res {
            let label = sc.to_string();
            reg.failures
                .push((format!("adhoc:{label}"), note_err(&label, e)));
        }
        res
    }

    fn unregister(&self, id: u32) -> Result<(), HotkeyError> {
        let mut mapped = None;
        for s in &mut self.registry.lock().expect("reg").slots {
            if s.boot == Some(id) || s.cur == Some(id) {
                mapped = Some(s.cur.take());
                break;
            }
        }
        match mapped {
            Some(Some(active)) => self.unregister_raw(active),
            Some(None) => Ok(()),
            None => self.unregister_raw(id),
        }
    }

    fn event_source(&self) -> Box<dyn HotkeyEventSource> {
        let (tx, inner_rx) = flume::bounded(CHANNEL_CAPACITY);
        let (stop_tx, stop_rx) = flume::bounded(1);
        let src = self.inner.event_source();
        let bridge = std::thread::spawn(move || {
            while let Some(ev) = src.wait_event(&stop_rx) {
                if tx.send(ev).is_err() {
                    break;
                }
            }
        });
        Box::new(MergedSource {
            inner_rx,
            preempt_rx: self.preempt_rx.clone(),
            registry: Arc::clone(&self.registry),
            listener: Arc::clone(&self.listener),
            stop_tx: Some(stop_tx),
            bridge: Some(bridge),
        })
    }

    fn supported_targets(&self) -> &'static [TargetPlatform] {
        self.inner.supported_targets()
    }
    fn supported_engines(&self) -> &'static [EngineKind] {
        self.inner.supported_engines()
    }
}

struct MergedSource {
    inner_rx: flume::Receiver<RawHotkeyEvent>,
    preempt_rx: flume::Receiver<RawHotkeyEvent>,
    registry: Arc<Mutex<LiveRegistry>>,
    listener: Arc<dyn HotkeyListener>,
    stop_tx: Option<flume::Sender<()>>,
    bridge: Option<JoinHandle<()>>,
}

impl HotkeyEventSource for MergedSource {
    fn wait_event(&self, stop_rx: &flume::Receiver<()>) -> Option<RawHotkeyEvent> {
        loop {
            if !matches!(stop_rx.try_recv(), Err(flume::TryRecvError::Empty)) {
                return None;
            }
            let sel = flume::Selector::new().recv(stop_rx, |_| None);
            let raw = sel
                .recv(&self.preempt_rx, |r| r.ok())
                .recv(&self.inner_rx, |r| r.ok())
                .wait()?;
            let found = {
                let reg = self.registry.lock().expect("reg");
                reg.slots.iter().find_map(|s| {
                    (s.cur == Some(raw.native_id) && s.boot != Some(raw.native_id)).then(|| {
                        HotkeyEvent {
                            id: s.id.clone(),
                            shortcut: s.sc,
                            state: raw.state,
                        }
                    })
                })
            };
            if let Some(ev) = found {
                self.listener.on_hotkey(&ev);
                continue;
            }
            return Some(raw);
        }
    }
}

impl Drop for MergedSource {
    fn drop(&mut self) {
        if let Some(tx) = self.stop_tx.take() {
            let _ = tx.try_send(());
        }
        if let Some(h) = self.bridge.take() {
            let _ = h.join();
        }
    }
}
