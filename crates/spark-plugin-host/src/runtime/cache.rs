//! Compile each `.wasm` once and reuse its `InstancePre`.
//!
//! `OnceCell` collapses concurrent first loads of the same path so a burst of queries
//! cannot compile the same component twice.

use std::path::Path;
use std::sync::atomic::Ordering;

use anyhow::Context;
use tokio::sync::OnceCell;

use super::setup::{lock, wt};
use super::{HostInner, SparkPluginPre, StoreState};
use wasmtime::component::Component;

#[derive(Clone)]
pub(super) struct CompiledPlugin {
    /// Retained so the compiled image stays addressable with its `InstancePre`.
    #[allow(dead_code)]
    pub component: Component,
    pub pre: SparkPluginPre<StoreState>,
}

impl HostInner {
    pub(super) async fn load_compiled(&self, path: &Path) -> anyhow::Result<CompiledPlugin> {
        let cell = {
            let mut slots = lock(&self.components);
            slots
                .entry(path.to_path_buf())
                .or_insert_with(|| std::sync::Arc::new(OnceCell::new()))
                .clone()
        };
        let compiled = cell.get_or_try_init(|| self.compile_path(path)).await?;
        Ok(compiled.clone())
    }

    async fn compile_path(&self, path: &Path) -> anyhow::Result<CompiledPlugin> {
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
