//! Structured concurrency lifecycle for search generations.

use std::future::Future;

use tokio_util::sync::CancellationToken;
use tokio_util::task::TaskTracker;

/// Structured concurrency lifecycle primitive (RAII cancellation + task draining).
#[derive(Clone, Default)]
pub struct TaskScope {
    token: CancellationToken,
    tracker: TaskTracker,
}

impl TaskScope {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn child(&self) -> Self {
        Self {
            token: self.token.child_token(),
            tracker: TaskTracker::new(),
        }
    }

    pub fn token(&self) -> CancellationToken {
        self.token.clone()
    }

    pub fn is_cancelled(&self) -> bool {
        self.token.is_cancelled()
    }

    pub fn cancel(&self) {
        self.token.cancel();
    }

    pub fn spawn<F>(&self, future: F) -> tokio::task::JoinHandle<F::Output>
    where
        F: Future + Send + 'static,
        F::Output: Send + 'static,
    {
        self.tracker.spawn(future)
    }

    pub async fn close(&self) {
        self.token.cancel();
        self.tracker.close();
        self.tracker.wait().await;
    }
}

/// Trait for async resources that support graceful cancellation and task draining.
pub trait AsyncClose {
    fn close(&self) -> impl Future<Output = ()> + Send;
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    use super::TaskScope;

    #[tokio::test(flavor = "current_thread")]
    async fn child_cancellation_propagates_and_close_drains_tasks() {
        let parent = TaskScope::new();
        let child_a = parent.child();
        let child_b = parent.child();

        child_a.cancel();
        assert!(child_a.is_cancelled());
        assert!(!child_b.is_cancelled());
        assert!(!parent.is_cancelled());

        let finished = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&finished);
        parent.spawn(async move {
            tokio::task::yield_now().await;
            flag.store(true, Ordering::Release);
        });
        parent.close().await;
        assert!(parent.is_cancelled());
        assert!(child_b.is_cancelled());
        assert!(finished.load(Ordering::Acquire));
    }
}
