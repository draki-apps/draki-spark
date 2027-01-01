//! Deterministic BDD I/O fixture layer.
//!
//! When `SPARK_BDD_FIXTURE=<path.json>` is set at process launch, Spark serves
//! apps, OS permissions, active context, exec stubs, browser tabs, AX windows
//! and menus, secrets, OCR, and screen colors deterministically across macOS,
//! Linux, and Windows.
//!
//! In normal production runs the env var is unset and [`active`] returns `None`
//! via a single atomic + `OnceLock` check with effectively zero overhead.

mod permissions;
mod runtime;
mod runtime_state;
mod schema;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_hooks;

use std::cell::RefCell;
use std::future::Future;
use std::path::Path;
use std::pin::Pin;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};
use std::task::{Context, Poll};

pub use runtime::BddFixtureRuntime;
pub use schema::{
    BddFixture, ExecStubMatch, FixtureApp, FixtureBrowserTab, FixtureContext, FixtureExecStub,
    FixtureMenuItem, FixtureWindow, RecordedAction,
};

/// Environment variable pointing to a JSON [`BddFixture`] file.
pub const ENV_VAR: &str = "SPARK_BDD_FIXTURE";

static PROCESS_FIXTURE: OnceLock<Option<Arc<BddFixtureRuntime>>> = OnceLock::new();
static SCOPED_OVERRIDE_DEPTH: AtomicUsize = AtomicUsize::new(0);

thread_local! {
    static SCOPED_FIXTURE: RefCell<Option<Arc<BddFixtureRuntime>>> = const { RefCell::new(None) };
}

/// Returns the active BDD fixture runtime, or `None` in production.
pub fn active() -> Option<Arc<BddFixtureRuntime>> {
    if SCOPED_OVERRIDE_DEPTH.load(Ordering::Relaxed) > 0
        && let Some(scoped) = SCOPED_FIXTURE.with(|slot| slot.borrow().clone())
    {
        return Some(scoped);
    }
    PROCESS_FIXTURE
        .get_or_init(load_from_env)
        .as_ref()
        .map(Arc::clone)
}

/// RAII guard that activates a thread-local fixture without touching process env vars.
pub struct TestFixtureGuard {
    previous: Option<Arc<BddFixtureRuntime>>,
}

impl TestFixtureGuard {
    /// Installs `runtime` on the current thread until this guard is dropped.
    pub fn enter(runtime: impl Into<Arc<BddFixtureRuntime>>) -> Self {
        let runtime = runtime.into();
        SCOPED_OVERRIDE_DEPTH.fetch_add(1, Ordering::Relaxed);
        let previous = SCOPED_FIXTURE.with(|slot| slot.borrow_mut().replace(runtime));
        Self { previous }
    }
}

impl Drop for TestFixtureGuard {
    fn drop(&mut self) {
        let previous = self.previous.take();
        SCOPED_FIXTURE.with(|slot| {
            *slot.borrow_mut() = previous;
        });
        SCOPED_OVERRIDE_DEPTH.fetch_sub(1, Ordering::Relaxed);
    }
}

/// Runs `work` with a thread-local fixture active (never mutates process env vars).
pub fn with_test_fixture<R>(
    fixture: impl Into<Arc<BddFixtureRuntime>>,
    work: impl FnOnce() -> R,
) -> R {
    let _guard = TestFixtureGuard::enter(fixture);
    work()
}

/// Future wrapper that re-enters the scoped fixture around every poll, keeping
/// thread-local isolation intact across async `.await` points and worker migrations.
pub struct ScopedFixtureFuture<Fut> {
    runtime: Arc<BddFixtureRuntime>,
    inner: Pin<Box<Fut>>,
}

impl<Fut: Future> Future for ScopedFixtureFuture<Fut> {
    type Output = Fut::Output;

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let _guard = TestFixtureGuard::enter(Arc::clone(&self.runtime));
        self.inner.as_mut().poll(cx)
    }
}

/// Runs an async future with a scoped fixture active across every `.await`.
pub fn with_test_fixture_async<Fut: Future>(
    fixture: impl Into<Arc<BddFixtureRuntime>>,
    future: Fut,
) -> ScopedFixtureFuture<Fut> {
    ScopedFixtureFuture {
        runtime: fixture.into(),
        inner: Box::pin(future),
    }
}

/// Propagates an already-captured fixture (if any) into a blocking worker thread.
pub fn run_with_fixture<R>(
    captured: Option<Arc<BddFixtureRuntime>>,
    work: impl FnOnce() -> R,
) -> R {
    match captured {
        Some(runtime) => with_test_fixture(runtime, work),
        None => work(),
    }
}

fn load_from_env() -> Option<Arc<BddFixtureRuntime>> {
    let raw = std::env::var_os(ENV_VAR)?;
    if raw.is_empty() {
        return None;
    }
    let path = Path::new(&raw);
    match BddFixtureRuntime::from_file(path) {
        Ok(runtime) => Some(Arc::new(runtime)),
        Err(err) => {
            eprintln!(
                "spark bdd_fixture: failed to load {}: {err:#}",
                path.display()
            );
            None
        }
    }
}
