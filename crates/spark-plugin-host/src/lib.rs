//! Asynchronous, sandboxed host for data-only WebAssembly components.

mod manifest;
mod permissions;
mod runtime;

pub use manifest::{PluginManifest, PluginPermissions, PluginRecord, discover_plugins};
pub use permissions::{PermissionError, PermissionGuard};
pub use runtime::WasmPluginHost;
