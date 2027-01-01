use std::path::PathBuf;
use std::sync::Arc;

use tokio_util::sync::CancellationToken;
use wasmtime::Store;
use wasmtime::component::ResourceTable;

use super::setup::{empty_wasi, store_limits};
use super::{HostInner, PluginEntry, StoreState};

/// Per-invocation guard carried on the store instead of thread-locals.
#[derive(Debug, Clone, Default)]
pub(super) struct CallContext {
    pub depth: u8,
    pub delegated_read_path: Option<PathBuf>,
}

pub(super) fn open_store(
    inner: &Arc<HostInner>,
    entry: &PluginEntry,
    cancel: &CancellationToken,
) -> Store<StoreState> {
    open_store_with(inner, entry, cancel, CallContext::default())
}

pub(super) fn open_store_with(
    inner: &Arc<HostInner>,
    entry: &PluginEntry,
    cancel: &CancellationToken,
    call_ctx: CallContext,
) -> Store<StoreState> {
    let state = StoreState {
        wasi: empty_wasi(),
        table: ResourceTable::new(),
        limits: store_limits(entry.memory_bytes),
        guard: entry.guard.clone(),
        cancel: cancel.clone(),
        scope_cancel: inner.scope_token.clone(),
        plugin_id: entry.record.manifest.id.clone(),
        http: inner.http.clone(),
        host: Arc::clone(inner),
        call_ctx,
    };
    let mut store = Store::new(&inner.engine, state);
    store.limiter(|state| &mut state.limits);
    store.epoch_deadline_async_yield_and_update(1);
    store.set_epoch_deadline(1);
    store
}
