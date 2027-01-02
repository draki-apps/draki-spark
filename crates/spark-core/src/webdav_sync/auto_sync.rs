use super::config::WebDavConfig;
use super::fsutil::unix_now_ms;

pub const DEFAULT_PUSH_DEBOUNCE_MS: i64 = 15_000;
const MIN_PUSH_DEBOUNCE_MS: i64 = 250;
const INITIAL_FAILURE_BACKOFF_MS: i64 = 30_000;

/// Debounced background sync policy tracker for Quick Notes auto-save and periodic remote pulls.
#[derive(Debug, Clone)]
pub struct AutoSyncCoordinator {
    config: WebDavConfig,
    debounce_ms: i64,
    dirty_since_ms: Option<i64>,
    last_edit_ms: Option<i64>,
    last_push_ms: Option<i64>,
    last_pull_ms: Option<i64>,
    last_failure_ms: Option<i64>,
    consecutive_failures: u32,
    next_retry_after_ms: Option<i64>,
}

impl Default for AutoSyncCoordinator {
    fn default() -> Self {
        Self::new(WebDavConfig::default())
    }
}

impl AutoSyncCoordinator {
    pub fn new(config: WebDavConfig) -> Self {
        let initial_sync = config.last_sync_ms;
        Self {
            config,
            debounce_ms: DEFAULT_PUSH_DEBOUNCE_MS,
            dirty_since_ms: None,
            last_edit_ms: None,
            last_push_ms: initial_sync,
            last_pull_ms: initial_sync,
            last_failure_ms: None,
            consecutive_failures: 0,
            next_retry_after_ms: None,
        }
    }

    pub fn with_debounce_ms(mut self, debounce_ms: i64) -> Self {
        self.debounce_ms = debounce_ms.max(MIN_PUSH_DEBOUNCE_MS);
        self
    }

    pub fn update_config(&mut self, config: WebDavConfig) {
        if self.last_pull_ms.is_none() {
            self.last_pull_ms = config.last_sync_ms;
        }
        if self.last_push_ms.is_none() {
            self.last_push_ms = config.last_sync_ms;
        }
        let endpoint_repaired =
            endpoint_changed(&self.config, &config) || (!self.config.enabled && config.enabled);
        self.config = config;
        if endpoint_repaired {
            self.clear_backoff();
        } else if let (Some(failed_at), Some(retry_at)) =
            (self.last_failure_ms, self.next_retry_after_ms)
        {
            let max_retry_at = failed_at.saturating_add(self.max_backoff_ms());
            if retry_at > max_retry_at {
                self.next_retry_after_ms = Some(max_retry_at);
            }
        }
    }

    pub fn config(&self) -> &WebDavConfig {
        &self.config
    }

    pub fn is_active(&self) -> bool {
        self.config.enabled && !self.config.server_url.trim().is_empty() && self.config.auto_sync
    }

    pub fn is_dirty(&self) -> bool {
        self.last_edit_ms.is_some()
    }

    pub fn debounce_ms(&self) -> i64 {
        self.debounce_ms
    }

    pub fn interval_ms(&self) -> i64 {
        (self.config.effective_sync_interval_secs() as i64) * 1_000
    }

    pub fn consecutive_failures(&self) -> u32 {
        self.consecutive_failures
    }

    pub fn next_retry_after_ms(&self) -> Option<i64> {
        self.next_retry_after_ms
    }

    pub fn last_push_ms(&self) -> Option<i64> {
        self.last_push_ms
    }

    pub fn last_pull_ms(&self) -> Option<i64> {
        self.last_pull_ms
    }

    /// Marks local state dirty using the current system timestamp, resetting the debounce window.
    pub fn mark_dirty(&mut self) {
        self.mark_dirty_at(unix_now_ms().unwrap_or(0));
    }

    /// Marks local state dirty at `now_ms` so rapid keystrokes coalesce into one push.
    pub fn mark_dirty_at(&mut self, now_ms: i64) {
        self.dirty_since_ms.get_or_insert(now_ms);
        self.last_edit_ms = Some(now_ms);
    }

    /// True once `debounce_ms` (default 15s) of quiet time has elapsed after the last edit.
    pub fn should_push(&self, now_ms: i64) -> bool {
        if !self.is_active() || self.in_backoff(now_ms) {
            return false;
        }
        self.last_edit_ms
            .is_some_and(|edit_ms| now_ms.saturating_sub(edit_ms) >= self.debounce_ms)
    }

    /// True when clean (no unpushed local edits) and the clamped `sync_interval_secs` has elapsed.
    pub fn should_pull(&self, now_ms: i64) -> bool {
        if !self.is_active() || self.is_dirty() || self.in_backoff(now_ms) {
            return false;
        }
        match self.last_pull_ms {
            None => true,
            Some(last_ms) => now_ms.saturating_sub(last_ms) >= self.interval_ms(),
        }
    }

    /// Records a successful push covering local edits up to `now_ms`.
    ///
    /// If a newer edit arrived strictly after `now_ms` (while the push was in flight),
    /// dirty state is preserved for that newer edit so it is never silently dropped.
    pub fn record_push_succeeded(&mut self, now_ms: i64) {
        if let Some(edit_ms) = self.last_edit_ms
            && edit_ms > now_ms
        {
            self.dirty_since_ms = Some(edit_ms);
        } else {
            self.dirty_since_ms = None;
            self.last_edit_ms = None;
        }
        self.last_push_ms = Some(now_ms);
        self.clear_backoff();
    }

    pub fn record_pull_succeeded(&mut self, now_ms: i64) {
        self.last_pull_ms = Some(now_ms);
        self.clear_backoff();
    }

    pub fn record_sync_failed(&mut self, now_ms: i64) {
        let shift = self.consecutive_failures.min(6);
        self.consecutive_failures = self.consecutive_failures.saturating_add(1);
        let backoff = INITIAL_FAILURE_BACKOFF_MS
            .saturating_mul(1_i64 << shift)
            .min(self.max_backoff_ms());
        self.last_failure_ms = Some(now_ms);
        self.next_retry_after_ms = Some(now_ms.saturating_add(backoff));
    }

    fn max_backoff_ms(&self) -> i64 {
        self.interval_ms().max(INITIAL_FAILURE_BACKOFF_MS)
    }

    fn clear_backoff(&mut self) {
        self.last_failure_ms = None;
        self.consecutive_failures = 0;
        self.next_retry_after_ms = None;
    }

    fn in_backoff(&self, now_ms: i64) -> bool {
        self.next_retry_after_ms
            .is_some_and(|retry_at| now_ms < retry_at)
    }
}

fn endpoint_changed(prev: &WebDavConfig, next: &WebDavConfig) -> bool {
    prev.server_url.trim() != next.server_url.trim()
        || prev.remote_path.trim() != next.remote_path.trim()
        || prev.username != next.username
        || prev.password != next.password
        || prev.allow_insecure_http != next.allow_insecure_http
}
