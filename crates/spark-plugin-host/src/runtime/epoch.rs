//! Demand-driven Wasmtime epoch pump and RAII invocation cancellation.
//!
//! When no `Store` is active, the background epoch task sleeps on [`tokio::sync::Notify`] with
//! zero periodic wakeups. Opening a `Store` acquires an RAII [`EpochLease`] that wakes the pump
//! on the `0 -> 1` transition; dropping the last `Store` (whether by completion, timeout, or
//! keystroke cancellation) signals `epoch_idle` and parks the pump immediately.

use std::sync::Arc;
use std::sync::atomic::Ordering;

use tokio_util::sync::CancellationToken;

use super::setup::lock;
use super::{EPOCH_INTERVAL, HostInner, WasmPluginHost};

/// Cancels an invocation-scoped child [`CancellationToken`] whenever its future finishes, times
/// out, or is dropped/aborted by a superseded search generation.
pub(super) struct CancelOnDrop(pub CancellationToken);

impl Drop for CancelOnDrop {
    fn drop(&mut self) {
        self.0.cancel();
    }
}

/// RAII lease held by every active `StoreState` so the epoch ticker runs only while Wasm executes.
pub(super) struct EpochLease {
    host: Arc<HostInner>,
}

impl Drop for EpochLease {
    fn drop(&mut self) {
        if !(self.host.active_stores.fetch_sub(1, Ordering::AcqRel) == 1) {
            return;
        }
        self.host.epoch_idle.notify_waiters();
    }
}

struct EpochTaskGuard {
    host: Arc<HostInner>,
}

impl Drop for EpochTaskGuard {
    fn drop(&mut self) {
        self.host.epoch_running.store(false, Ordering::Release);
    }
}

impl HostInner {
    pub(super) fn acquire_epoch_lease(self: &Arc<Self>) -> EpochLease {
        self.ensure_epoch_pump();
        if self.active_stores.fetch_add(1, Ordering::AcqRel) == 0 {
            self.epoch_wake.notify_one();
        }
        EpochLease {
            host: Arc::clone(self),
        }
    }

    pub(super) fn ensure_epoch_pump(self: &Arc<Self>) {
        let Ok(handle) = tokio::runtime::Handle::try_current() else {
            return;
        };
        {
            let mut slot = lock(&self.runtime_handle);
            if slot.is_none() {
                *slot = Some(handle);
            }
        }
        if self
            .epoch_running
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            return;
        }
        let inner = Arc::clone(self);
        let shutdown = self.tasks.token();
        self.tasks.spawn(async move {
            let _guard = EpochTaskGuard {
                host: Arc::clone(&inner),
            };
            tokio::select! {
                biased;
                _ = shutdown.cancelled() => {}
                _ = epoch_pump(inner) => {}
            }
        });
    }

    #[cfg(test)]
    pub(super) fn epoch_tick_count(&self) -> usize {
        self.epoch_ticks.load(Ordering::Acquire)
    }

    #[cfg(test)]
    pub(super) fn active_store_count(&self) -> usize {
        self.active_stores.load(Ordering::Acquire)
    }
}

impl WasmPluginHost {
    pub(super) fn arm_epoch(&self) {
        self.inner.ensure_epoch_pump();
    }
}

pub(super) async fn epoch_pump(inner: Arc<HostInner>) {
    loop {
        let wake = inner.epoch_wake.notified();
        tokio::pin!(wake);
        wake.as_mut().enable();
        if inner.active_stores.load(Ordering::Acquire) == 0 {
            wake.await;
        }
        let start = tokio::time::Instant::now() + EPOCH_INTERVAL;
        let mut ticker = tokio::time::interval_at(start, EPOCH_INTERVAL);
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        while inner.active_stores.load(Ordering::Acquire) > 0 {
            let idle = inner.epoch_idle.notified();
            tokio::pin!(idle);
            idle.as_mut().enable();
            if inner.active_stores.load(Ordering::Acquire) == 0 {
                break;
            }
            tokio::select! {
                biased;
                _ = idle => {
                    if inner.active_stores.load(Ordering::Acquire) == 0 {
                        break;
                    }
                }
                _ = ticker.tick() => {
                    if inner.active_stores.load(Ordering::Acquire) == 0 {
                        break;
                    }
                    inner.engine.increment_epoch();
                    inner.epoch_ticks.fetch_add(1, Ordering::Release);
                }
            }
        }
    }
}
