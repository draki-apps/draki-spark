//! Summon-time active context: plugin context providers first, built-in registry second.
//!
//! `ContextProviderRegistry::probe` intentionally does not fall through when its best match
//! abstains. Plugins are layered in front of it here instead: every claiming plugin may abstain
//! (`Ok(None)`, error, timeout, invalid path) and the built-in registry still runs afterwards.

use std::future::Future;
use std::sync::Arc;
use std::time::Duration;

use spark_core::{ActiveContext, ContextProviderRegistry, FrontmostAppRef};
use tokio_util::sync::CancellationToken;

use crate::plugin_hub::PluginHub;

/// Shared budget for every claiming plugin (process-tree + tmux queries fit well inside it).
pub(in crate::runtime_bridge) const PLUGIN_CONTEXT_BUDGET: Duration = Duration::from_millis(260);
/// Budget for the built-in registry fallback, unchanged from before plugins existed.
pub(in crate::runtime_bridge) const BUILTIN_CONTEXT_BUDGET: Duration = Duration::from_millis(320);

pub(in crate::runtime_bridge) async fn probe_active_context(
    hub: Arc<PluginHub>,
    app: FrontmostAppRef,
) -> Option<ActiveContext> {
    let plugin_stage = async {
        if bdd_fixture_context_active() || !hub.plugin_claims_context(&app) {
            return None;
        }
        hub.resolve_plugin_context(&app, PLUGIN_CONTEXT_BUDGET, CancellationToken::new())
            .await
    };
    let fallback_app = app.clone();
    resolve_with_fallback(plugin_stage, move || builtin_probe(fallback_app)).await
}

/// Returns the plugin context when it is non-empty; otherwise awaits `builtin`.
pub(in crate::runtime_bridge) async fn resolve_with_fallback<P, B, BF>(
    plugin_stage: P,
    builtin: B,
) -> Option<ActiveContext>
where
    P: Future<Output = Option<ActiveContext>>,
    B: FnOnce() -> BF,
    BF: Future<Output = Option<ActiveContext>>,
{
    if let Some(ctx) = plugin_stage.await.filter(|ctx| !ctx.is_empty()) {
        return Some(ctx);
    }
    builtin().await
}

async fn builtin_probe(app: FrontmostAppRef) -> Option<ActiveContext> {
    Arc::new(ContextProviderRegistry::with_defaults())
        .probe_async(app, BUILTIN_CONTEXT_BUDGET)
        .await
}

/// BDD fixtures pin the active context; plugins must not override them.
fn bdd_fixture_context_active() -> bool {
    spark_core::bdd_fixture::active().is_some_and(|fixture| fixture.active_context().is_some())
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use spark_core::{ActiveContext, ContextProvider, ContextProviderRegistry, FrontmostAppRef};

    use super::resolve_with_fallback;

    struct FakeTerminal;

    impl ContextProvider for FakeTerminal {
        fn id(&self) -> &'static str {
            "fake-terminal"
        }

        fn matches(&self, app: &FrontmostAppRef) -> bool {
            app.name.as_deref() == Some("Ghostty")
        }

        fn probe(&self, app: &FrontmostAppRef) -> Option<ActiveContext> {
            Some(context("fake-terminal", app, "/builtin"))
        }
    }

    fn ghostty() -> FrontmostAppRef {
        FrontmostAppRef {
            pid: Some(9),
            bundle_id: Some("com.mitchellh.ghostty".to_string()),
            name: Some("Ghostty".to_string()),
        }
    }

    fn context(id: &str, app: &FrontmostAppRef, dir: &str) -> ActiveContext {
        ActiveContext {
            provider_id: id.to_string(),
            source_app: app.name.clone().unwrap_or_default(),
            source_bundle_id: app.bundle_id.clone().unwrap_or_default(),
            source_pid: app.pid,
            active_dir: Some(PathBuf::from(dir)),
            selected_files: Vec::new(),
        }
    }

    fn registry() -> ContextProviderRegistry {
        let mut registry = ContextProviderRegistry::default();
        registry.register(Arc::new(FakeTerminal));
        registry
    }

    #[tokio::test]
    async fn plugin_abstaining_falls_back_to_the_builtin_registry() {
        let app = ghostty();
        let ctx = resolve_with_fallback(async { None }, || async { registry().probe(&app) })
            .await
            .expect("builtin context");
        assert_eq!(ctx.provider_id, "fake-terminal");
        assert_eq!(ctx.active_dir, Some(PathBuf::from("/builtin")));
    }

    #[tokio::test]
    async fn empty_plugin_context_also_falls_back() {
        let app = ghostty();
        let mut empty = context("tmux", &app, "/x");
        empty.active_dir = None;
        let ctx = resolve_with_fallback(async { Some(empty) }, || async { registry().probe(&app) })
            .await
            .expect("builtin context");
        assert_eq!(ctx.provider_id, "fake-terminal");
    }

    #[tokio::test]
    async fn plugin_context_wins_without_running_the_builtin() {
        let app = ghostty();
        let builtin_calls = AtomicUsize::new(0);
        let plugin = context("tmux", &app, "/pane");
        let ctx = resolve_with_fallback(async { Some(plugin) }, || async {
            builtin_calls.fetch_add(1, Ordering::SeqCst);
            registry().probe(&app)
        })
        .await
        .expect("plugin context");
        assert_eq!(ctx.provider_id, "tmux");
        assert_eq!(ctx.active_dir, Some(PathBuf::from("/pane")));
        assert_eq!(builtin_calls.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn both_stages_abstaining_yields_none() {
        let other = FrontmostAppRef {
            pid: None,
            bundle_id: None,
            name: Some("Notes".to_string()),
        };
        let ctx =
            resolve_with_fallback(async { None }, || async { registry().probe(&other) }).await;
        assert!(ctx.is_none());
    }
}
