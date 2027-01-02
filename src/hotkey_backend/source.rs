//! Merged native + macOS `CGEventTap` event source with retired-boot-ID suppression.

use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

use draki_plugin_global_hotkey::{HotkeyEvent, HotkeyEventSource, HotkeyListener, RawHotkeyEvent};

use super::{CHANNEL_CAPACITY, LiveRegistry, lock_poison_safe};

enum EventRoute {
    DynamicDispatch(HotkeyEvent),
    ForwardBoot(RawHotkeyEvent),
    DropRetiredBoot,
}

pub(super) struct MergedSource {
    inner_rx: flume::Receiver<RawHotkeyEvent>,
    preempt_rx: flume::Receiver<RawHotkeyEvent>,
    registry: Arc<Mutex<LiveRegistry>>,
    listener: Arc<dyn HotkeyListener>,
    stop_tx: Option<flume::Sender<()>>,
    bridge: Option<JoinHandle<()>>,
}

impl MergedSource {
    pub(super) fn spawn(
        src: Box<dyn HotkeyEventSource>,
        preempt_rx: flume::Receiver<RawHotkeyEvent>,
        registry: Arc<Mutex<LiveRegistry>>,
        listener: Arc<dyn HotkeyListener>,
    ) -> Self {
        let (tx, inner_rx) = flume::bounded(CHANNEL_CAPACITY);
        let (stop_tx, stop_rx) = flume::bounded(1);
        let bridge = std::thread::spawn(move || {
            while let Some(ev) = src.wait_event(&stop_rx) {
                if tx.send(ev).is_err() {
                    break;
                }
            }
        });
        Self {
            inner_rx,
            preempt_rx,
            registry,
            listener,
            stop_tx: Some(stop_tx),
            bridge: Some(bridge),
        }
    }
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
            let route = {
                let reg = lock_poison_safe(&self.registry);
                if let Some(slot) = reg
                    .slots
                    .iter()
                    .find(|s| s.cur == Some(raw.native_id) && s.boot != Some(raw.native_id))
                {
                    EventRoute::DynamicDispatch(HotkeyEvent {
                        id: slot.id.clone(),
                        shortcut: slot.sc,
                        state: raw.state,
                    })
                } else if reg
                    .slots
                    .iter()
                    .any(|s| s.cur == Some(raw.native_id) && s.boot == Some(raw.native_id))
                {
                    EventRoute::ForwardBoot(raw)
                } else if reg.slots.iter().any(|s| s.boot == Some(raw.native_id)) {
                    EventRoute::DropRetiredBoot
                } else {
                    EventRoute::ForwardBoot(raw)
                }
            };
            match route {
                EventRoute::DynamicDispatch(ev) => self.listener.on_hotkey(&ev),
                EventRoute::DropRetiredBoot => {}
                EventRoute::ForwardBoot(ev) => return Some(ev),
            }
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
