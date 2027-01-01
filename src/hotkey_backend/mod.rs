//! Preempting global hotkey backend that never aborts boot on shortcut conflicts.
//!
//! Tries the native desktop `global-hotkey` backend first. When the OS or another
//! app already owns a shortcut (such as macOS `Ctrl+Space` input-source switching
//! or `Cmd+Space` Spotlight), Spark installs a macOS `CGEventTap` to preempt and
//! swallow that shortcut directly, and always degrades gracefully instead of
//! failing `GlobalHotkeyPlugin::on_boot`.

mod keycodes;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(test)]
mod tests;

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

use draki_plugin_global_hotkey::{
    HotkeyBackend, HotkeyError, HotkeyEventSource, NativeHotkeyBackend, RawHotkeyEvent, Shortcut,
};
use draki_runtime::{EngineKind, TargetPlatform};

const SYNTHETIC_ID_BASE: u32 = 0x8000_0000;
const CHANNEL_CAPACITY: usize = 64;

/// Decorator over [`NativeHotkeyBackend`] that preempts conflicting shortcuts
/// instead of returning a fatal boot error.
pub struct PreemptingHotkeyBackend {
    inner: Arc<dyn HotkeyBackend>,
    next_synthetic_id: AtomicU32,
    #[cfg_attr(not(any(target_os = "macos", test)), allow(dead_code))]
    preempt_tx: flume::Sender<RawHotkeyEvent>,
    preempt_rx: flume::Receiver<RawHotkeyEvent>,
    preempted: Arc<Mutex<Vec<(u32, Shortcut)>>>,
    #[cfg(target_os = "macos")]
    tap: Mutex<Option<macos::EventTapGuard>>,
    #[cfg(target_os = "macos")]
    install_macos_tap: bool,
}

impl PreemptingHotkeyBackend {
    pub fn new() -> Self {
        Self::with_inner(Arc::new(NativeHotkeyBackend::new()), true)
    }

    pub(crate) fn with_inner(inner: Arc<dyn HotkeyBackend>, install_macos_tap: bool) -> Self {
        let (preempt_tx, preempt_rx) = flume::bounded(CHANNEL_CAPACITY);
        #[cfg(not(target_os = "macos"))]
        let _ = install_macos_tap;
        Self {
            inner,
            next_synthetic_id: AtomicU32::new(SYNTHETIC_ID_BASE + 1),
            preempt_tx,
            preempt_rx,
            preempted: Arc::new(Mutex::new(Vec::new())),
            #[cfg(target_os = "macos")]
            tap: Mutex::new(None),
            #[cfg(target_os = "macos")]
            install_macos_tap,
        }
    }

    #[cfg(target_os = "macos")]
    fn ensure_macos_tap(&self, shortcut: &Shortcut, native_err: &HotkeyError) {
        if !self.install_macos_tap {
            return;
        }
        let mut guard = self.tap.lock().expect("hotkey tap mutex poisoned");
        if guard.is_some() {
            eprintln!(
                "spark: preempting conflicting global hotkey `{shortcut}` via active macOS event tap (was: {native_err})"
            );
            return;
        }
        match macos::EventTapGuard::start(Arc::clone(&self.preempted), self.preempt_tx.clone()) {
            Some(tap) => {
                let mode = tap.mode_label();
                *guard = Some(tap);
                eprintln!(
                    "spark: preempted conflicting global hotkey `{shortcut}` via macOS {mode} event tap (was: {native_err})"
                );
            }
            None => {
                eprintln!(
                    "spark: global hotkey `{shortcut}` is already registered ({native_err}); grant Accessibility in Settings -> Permissions to preempt it"
                );
            }
        }
    }

    #[cfg(target_os = "macos")]
    fn release_macos_tap_if_empty(&self) {
        let empty = self
            .preempted
            .lock()
            .expect("preempted hotkeys mutex poisoned")
            .is_empty();
        if !(empty) {
            return;
        }
        *self.tap.lock().expect("hotkey tap mutex poisoned") = None;
    }
}

impl Default for PreemptingHotkeyBackend {
    fn default() -> Self {
        Self::new()
    }
}

impl HotkeyBackend for PreemptingHotkeyBackend {
    fn register(&self, shortcut: &Shortcut) -> Result<u32, HotkeyError> {
        match self.inner.register(shortcut) {
            Ok(native_id) => Ok(native_id),
            Err(err) => {
                let synthetic_id = self.next_synthetic_id.fetch_add(1, Ordering::Relaxed);
                {
                    let mut list = self
                        .preempted
                        .lock()
                        .expect("preempted hotkeys mutex poisoned");
                    list.retain(|(_, existing)| existing != shortcut);
                    list.push((synthetic_id, *shortcut));
                }
                #[cfg(target_os = "macos")]
                self.ensure_macos_tap(shortcut, &err);
                #[cfg(not(target_os = "macos"))]
                eprintln!(
                    "spark: global hotkey `{shortcut}` is already registered ({err}); Spark will keep running"
                );
                Ok(synthetic_id)
            }
        }
    }

    fn unregister(&self, native_id: u32) -> Result<(), HotkeyError> {
        if native_id >= SYNTHETIC_ID_BASE {
            {
                let mut list = self
                    .preempted
                    .lock()
                    .expect("preempted hotkeys mutex poisoned");
                list.retain(|(id, _)| *id != native_id);
            }
            #[cfg(target_os = "macos")]
            self.release_macos_tap_if_empty();
            return Ok(());
        }
        self.inner.unregister(native_id)
    }

    fn event_source(&self) -> Box<dyn HotkeyEventSource> {
        let (inner_tx, inner_rx) = flume::bounded(CHANNEL_CAPACITY);
        let (bridge_stop_tx, bridge_stop_rx) = flume::bounded(1);
        let inner_source = self.inner.event_source();
        let bridge = std::thread::Builder::new()
            .name("spark-hotkey-bridge".to_string())
            .spawn(move || {
                while let Some(event) = inner_source.wait_event(&bridge_stop_rx) {
                    if inner_tx.send(event).is_err() {
                        break;
                    }
                }
            })
            .ok();

        Box::new(MergedHotkeyEventSource {
            inner_rx,
            preempt_rx: self.preempt_rx.clone(),
            bridge_stop_tx: Some(bridge_stop_tx),
            bridge,
        })
    }

    fn supported_targets(&self) -> &'static [TargetPlatform] {
        self.inner.supported_targets()
    }

    fn supported_engines(&self) -> &'static [EngineKind] {
        self.inner.supported_engines()
    }
}

struct MergedHotkeyEventSource {
    inner_rx: flume::Receiver<RawHotkeyEvent>,
    preempt_rx: flume::Receiver<RawHotkeyEvent>,
    bridge_stop_tx: Option<flume::Sender<()>>,
    bridge: Option<JoinHandle<()>>,
}

impl HotkeyEventSource for MergedHotkeyEventSource {
    fn wait_event(&self, stop_rx: &flume::Receiver<()>) -> Option<RawHotkeyEvent> {
        if !matches!(stop_rx.try_recv(), Err(flume::TryRecvError::Empty)) {
            return None;
        }
        flume::Selector::new()
            .recv(stop_rx, |_| None)
            .recv(&self.preempt_rx, |res| res.ok())
            .recv(&self.inner_rx, |res| res.ok())
            .wait()
    }
}

impl Drop for MergedHotkeyEventSource {
    fn drop(&mut self) {
        if let Some(tx) = self.bridge_stop_tx.take() {
            let _ = tx.try_send(());
        }
        if let Some(handle) = self.bridge.take() {
            let _ = handle.join();
        }
    }
}
