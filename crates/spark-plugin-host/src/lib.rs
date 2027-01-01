//! Asynchronous, sandboxed host for data-only WebAssembly components.

mod manifest;
mod permissions;
mod runtime;

pub use manifest::{
    OcrCapabilityManifest, PluginManifest, PluginProvides, PluginRecord, PreviewCapabilityManifest,
    discover_plugins,
};
pub use permissions::{PermissionError, PermissionGuard, PluginPermissions};
pub use runtime::WasmPluginHost;
