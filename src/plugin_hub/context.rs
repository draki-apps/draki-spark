//! Plugin-contributed frontmost-app context providers (`[provides.context_provider]`).

use std::time::Duration;

use spark_core::{ActiveContext, FrontmostAppRef};
use tokio_util::sync::CancellationToken;

use super::PluginHub;

impl PluginHub {
    /// True when an enabled plugin statically claims `app`. Never wakes Wasm.
    pub fn plugin_claims_context(&self, app: &FrontmostAppRef) -> bool {
        self.wasm
            .as_ref()
            .is_some_and(|host| host.claims_context(app))
    }

    /// First valid context from claiming plugins within `budget`, or `None` so the caller can
    /// fall back to the built-in `ContextProviderRegistry`.
    pub async fn resolve_plugin_context(
        &self,
        app: &FrontmostAppRef,
        budget: Duration,
        cancel: CancellationToken,
    ) -> Option<ActiveContext> {
        let host = self.wasm.as_ref()?;
        host.resolve_context(app, budget, cancel).await
    }

    /// Pre-compiles enabled context-provider plugins. Call inside a Tokio runtime context.
    /// Unit tests skip warming so they never compile real plugins in the background.
    #[cfg_attr(test, allow(dead_code))]
    pub fn warm_context_providers(&self) {
        if let Some(host) = &self.wasm {
            host.warm_context_providers();
        }
    }
}
