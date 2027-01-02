//! Compile each `.wasm` once and reuse its `InstancePre`.
//!
//! `OnceCell` collapses concurrent first loads of the same path so a burst of queries
//! cannot compile the same component twice.
//!
//! The compile runs in a host-scoped task, never inside the query future. Every keystroke
//! cancels the previous search; if the query future owned the `OnceCell` initializer, that
//! cancel would drop the initializer while its `spawn_blocking` compile kept burning CPU, and
//! the next keystroke would start yet another compile of the same component. Detaching the
//! initializer lets superseded queries drop only their wait.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use anyhow::Context;
use tokio::sync::OnceCell;
use wasmtime::component::Component;

#[cfg(test)]
use super::setup::lock;
use super::setup::wt;
use super::{HostInner, PluginEntry, SparkPluginPre, StoreState};

#[derive(Clone)]
pub(super) struct CompiledPlugin {
    /// Retained so the compiled image stays addressable with its `InstancePre`.
    #[allow(dead_code)]
    pub component: Component,
    pub pre: SparkPluginPre<StoreState>,
}

pub(super) type CompileCell = Arc<OnceCell<CompiledPlugin>>;

impl HostInner {
    pub(super) async fn load_compiled_entry(
        self: &Arc<Self>,
        entry: &PluginEntry,
    ) -> anyhow::Result<CompiledPlugin> {
        if let Some(compiled) = entry.compile_cell.get() {
            return Ok(compiled.clone());
        }
        self.load_compiled_cell(&entry.compile_cell, &entry.record.wasm_path)
            .await
    }

    #[cfg(test)]
    pub(super) async fn load_compiled(
        self: &Arc<Self>,
        path: &Path,
    ) -> anyhow::Result<CompiledPlugin> {
        let cell = self.compile_cell(path);
        if let Some(compiled) = cell.get() {
            return Ok(compiled.clone());
        }
        self.load_compiled_cell(&cell, path).await
    }

    async fn load_compiled_cell(
        self: &Arc<Self>,
        cell: &CompileCell,
        path: &Path,
    ) -> anyhow::Result<CompiledPlugin> {
        let cell = Arc::clone(cell);
        let inner = Arc::clone(self);
        let wasm_path = path.to_path_buf();
        let shutdown = self.tasks.token();
        let init = self.tasks.spawn(async move {
            tokio::select! {
                biased;
                _ = shutdown.cancelled() => Err(anyhow::anyhow!("plugin host is shutting down")),
                compiled = cell.get_or_try_init(|| inner.compile_path(&wasm_path)) => {
                    compiled.cloned()
                }
            }
        });
        init.await.context("wasm compile task failed")?
    }

    #[cfg(test)]
    pub(super) fn compile_cell(&self, path: &Path) -> CompileCell {
        let mut map = lock(&self.components);
        if let Some(existing) = map.get(path) {
            return Arc::clone(existing);
        }
        Arc::clone(
            map.entry(path.to_path_buf())
                .or_insert_with(|| Arc::new(OnceCell::new())),
        )
    }

    async fn compile_path(&self, path: &Path) -> anyhow::Result<CompiledPlugin> {
        let _permit = self
            .compile_permits
            .acquire()
            .await
            .map_err(|_| anyhow::anyhow!("plugin host is shutting down"))?;
        self.compiles.fetch_add(1, Ordering::SeqCst);
        let engine = self.engine.clone();
        let wasm_path = path.to_path_buf();
        let component = tokio::task::spawn_blocking(move || -> anyhow::Result<Component> {
            let bytes = std::fs::read(&wasm_path)
                .with_context(|| format!("read wasm {}", wasm_path.display()))?;
            Component::from_binary(&engine, &bytes)
                .map_err(|err| anyhow::anyhow!("compile {}: {err:#}", wasm_path.display()))
        })
        .await
        .context("wasm compile task failed")??;
        let instance_pre = wt(self.linker.instantiate_pre(&component))?;
        let pre = wt(SparkPluginPre::new(instance_pre))
            .with_context(|| format!("prepare instance pre for {}", path.display()))?;
        Ok(CompiledPlugin { component, pre })
    }

    #[cfg(test)]
    pub(super) fn compile_count(&self) -> usize {
        self.compiles.load(Ordering::SeqCst)
    }
}
