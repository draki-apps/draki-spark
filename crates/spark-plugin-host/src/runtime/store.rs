use std::sync::Arc;

use tokio_util::sync::CancellationToken;
use wasmtime::Store;

use super::depth;
use super::setup::{empty_wasi, store_limits};
use super::{HostInner, PluginEntry, StoreState};
use wasmtime::component::ResourceTable;

pub(super) fn open_store(
    inner: &Arc<HostInner>,
    entry: &PluginEntry,
    cancel: &CancellationToken,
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
        preview_depth: depth::preview_depth(),
        ocr_depth: depth::ocr_depth(),
    };
    let mut store = Store::new(&inner.engine, state);
    store.limiter(|state| &mut state.limits);
    store.epoch_deadline_async_yield_and_update(1);
    store.set_epoch_deadline(1);
    store
}
