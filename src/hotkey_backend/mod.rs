//! OS-aware global hotkey backend with macOS preemption, non-macOS failure
//! reporting, poison-safe registries, and serialized live runtime re-registration.

mod keycodes;
mod live;
#[cfg(target_os = "macos")]
mod macos;
mod source;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_rebind;

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use draki_plugin_global_hotkey::{
    HotkeyBackend, HotkeyError, HotkeyEventSource, HotkeyListener, MockIoHotkeyBackend,
    NativeHotkeyBackend, RawHotkeyEvent, Shortcut,
};
use draki_runtime::{EngineKind, TargetPlatform};

use live::note_err;
pub use live::{
    active_registration_alert, install_global_backend, parse_shortcut_compat, stage_boot_hotkey,
    sync_live_hotkeys_from_runtime, unregister_all_live,
};

const SYNTHETIC_ID_BASE: u32 = 0x8000_0000;
pub(super) const CHANNEL_CAPACITY: usize = 64;

pub(super) fn lock_poison_safe<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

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
    pub(super) rebind_lock: Mutex<()>,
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
            rebind_lock: Mutex::new(()),
            #[cfg(target_os = "macos")]
            tap: Mutex::new(None),
            #[cfg(target_os = "macos")]
            install_tap,
        }
    }

    fn alloc_synthetic_id(&self) -> u32 {
        let mut current = self.next_synth.load(Ordering::Relaxed);
        loop {
            let base = current.max(SYNTHETIC_ID_BASE + 1);
            let next = if base == u32::MAX {
                SYNTHETIC_ID_BASE + 1
            } else {
                base + 1
            };
            match self.next_synth.compare_exchange_weak(
                current,
                next,
                Ordering::Relaxed,
                Ordering::Relaxed,
            ) {
                Ok(_) => return base,
                Err(actual) => current = actual,
            }
        }
    }

    pub fn sync_bindings(&self, desired: &[(String, String)]) -> Vec<(String, String)> {
        let _rebind_guard = lock_poison_safe(&self.rebind_lock);

        let mut deduped: Vec<(String, String)> = Vec::with_capacity(desired.len());
        for (id, raw) in desired {
            let trimmed_id = id.trim();
            if trimmed_id.is_empty() {
                continue;
            }
            if let Some(existing) = deduped.iter_mut().find(|(cur_id, _)| cur_id == trimmed_id) {
                existing.1.clone_from(raw);
            } else {
                deduped.push((trimmed_id.to_string(), raw.clone()));
            }
        }

        let mut parsed = Vec::with_capacity(deduped.len());
        let mut failures = Vec::new();
        for (id, raw) in &deduped {
            match parse_shortcut_compat(raw) {
                Ok(sc) => parsed.push((id.clone(), raw.clone(), sc)),
                Err(e) => failures.push((id.clone(), note_err(raw, &e))),
            }
        }

        let mut stale = Vec::new();
        {
            let mut reg = lock_poison_safe(&self.registry);
            for s in &mut reg.slots {
                if !parsed.iter().any(|(i, _, c)| i == &s.id && *c == s.sc)
                    && let Some(old) = s.cur.take()
                {
                    stale.push(old);
                }
            }
            reg.slots.retain(|s| {
                s.boot.is_some()
                    || s.cur.is_some()
                    || deduped.iter().any(|(want_id, _)| want_id == &s.id)
            });
        }
        for old in stale {
            let _ = self.unregister_raw(old);
        }

        for (id, raw, sc) in parsed {
            let (mut already_on, mut dup_owner) = (false, None);
            {
                let reg = lock_poison_safe(&self.registry);
                for s in &reg.slots {
                    if s.cur.is_some() && s.sc == sc {
                        if s.id == id {
                            already_on = true;
                        } else {
                            dup_owner = Some(s.id.clone());
                        }
                    }
                }
            }
            if already_on {
                continue;
            }
            if let Some(owner) = dup_owner {
                let mut reg = lock_poison_safe(&self.registry);
                if let Some(slot) = reg.slots.iter_mut().find(|s| s.id == id) {
                    slot.sc = sc;
                    slot.cur = None;
                }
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
            let mut reg = lock_poison_safe(&self.registry);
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

        lock_poison_safe(&self.registry)
            .failures
            .clone_from(&failures);
        let _ = NativeHotkeyBackend::drain_deferred_unregisters();
        failures
    }

    pub(super) fn unregister_all(&self) {
        let _rebind_guard = lock_poison_safe(&self.rebind_lock);
        let mut ids = Vec::new();
        {
            let mut reg = lock_poison_safe(&self.registry);
            for slot in &mut reg.slots {
                if let Some(id) = slot.cur.take() {
                    ids.push(id);
                }
            }
        }
        for id in ids {
            let _ = self.unregister_raw(id);
        }
        let _ = NativeHotkeyBackend::drain_deferred_unregisters();
    }

    fn register_raw(&self, sc: &Shortcut) -> Result<u32, HotkeyError> {
        match self.inner.register(sc) {
            Ok(id) => Ok(id),
            Err(err) if !self.allow_preempt => Err(err),
            #[cfg_attr(not(target_os = "macos"), allow(unused_variables))]
            Err(err) => {
                let synth = self.alloc_synthetic_id();
                {
                    let mut list = lock_poison_safe(&self.preempted);
                    list.retain(|(_, cur)| cur != sc);
                    list.push((synth, *sc));
                }
                #[cfg(target_os = "macos")]
                if self.install_tap {
                    let mut guard = lock_poison_safe(&self.tap);
                    if guard.is_none() {
                        let shared = Arc::clone(&self.preempted);
                        match macos::EventTapGuard::start(shared, self.preempt_tx.clone()) {
                            Some(t) => {
                                eprintln!("spark: preempted `{sc}` via {} tap", t.mode_label());
                                *guard = Some(t);
                            }
                            None => {
                                lock_poison_safe(&self.preempted)
                                    .retain(|(cur_id, _)| *cur_id != synth);
                                return Err(err);
                            }
                        }
                    }
                }
                Ok(synth)
            }
        }
    }

    pub(super) fn unregister_raw(&self, id: u32) -> Result<(), HotkeyError> {
        let (was_preempted, is_empty) = {
            let mut list = lock_poison_safe(&self.preempted);
            let before = list.len();
            list.retain(|(cur, _)| *cur != id);
            (list.len() != before, list.is_empty())
        };
        if was_preempted {
            #[cfg(target_os = "macos")]
            if is_empty {
                *lock_poison_safe(&self.tap) = None;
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
        let mut reg = lock_poison_safe(&self.registry);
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
        let mapped = {
            let mut reg = lock_poison_safe(&self.registry);
            if let Some(slot) = reg.slots.iter_mut().find(|s| s.cur == Some(id)) {
                Some(slot.cur.take())
            } else {
                reg.slots
                    .iter_mut()
                    .find(|s| s.boot == Some(id))
                    .map(|slot| slot.cur.take())
            }
        };
        match mapped {
            Some(Some(active)) => self.unregister_raw(active),
            Some(None) => Ok(()),
            None => self.unregister_raw(id),
        }
    }

    fn event_source(&self) -> Box<dyn HotkeyEventSource> {
        Box::new(source::MergedSource::spawn(
            self.inner.event_source(),
            self.preempt_rx.clone(),
            Arc::clone(&self.registry),
            Arc::clone(&self.listener),
        ))
    }

    fn supported_targets(&self) -> &'static [TargetPlatform] {
        self.inner.supported_targets()
    }

    fn supported_engines(&self) -> &'static [EngineKind] {
        self.inner.supported_engines()
    }
}
