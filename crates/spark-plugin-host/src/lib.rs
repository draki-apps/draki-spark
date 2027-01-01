//! Asynchronous, sandboxed host for data-only WebAssembly components.

mod manifest;
mod permissions;
mod runtime;

pub use manifest::{
    ContextActionManifest, ContextManifest, ContextProviderCapabilityManifest, GlobalMatchManifest,
    MatchEnv, OcrCapabilityManifest, PluginManifest, PluginProvides, PluginRecord,
    PreviewCapabilityManifest, ViewModeManifest, ViewsManifest, discover_plugins,
};
pub use permissions::{PermissionError, PermissionGuard, PluginPermissions};
pub use runtime::WasmPluginHost;
