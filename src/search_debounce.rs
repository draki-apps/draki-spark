//! Keystroke debounce for launcher search.
//!
//! Local synchronous / in-memory searches (`Apps`, `Calculator`, `System`, `Marks`,
//! `Dir Browse`, `Clipboard`, `Buffer`, `debounce_ms == 0` plugins, and global queries)
//! run immediately (`0ms`). Debouncing (`90-180ms+`) is reserved exclusively for async,
//! remote HTTP, or subprocess plugin / file-search queries.

use std::future::Future;
use std::sync::Mutex;
use std::time::Duration;

use spark_core::PluginTriggerMeta;
use tokio_util::sync::CancellationToken;

/// Minimum debounce floor applied ONLY to async / remote / subprocess queries.
pub const BASE_INPUT_DEBOUNCE: Duration = Duration::from_millis(90);

/// Active debounce wait for one search generation.
pub(super) struct DebouncePermit {
    pub(super) generation: u64,
    pub(super) cancel: CancellationToken,
}

/// Delay before a typed query may call the engine.
///
/// * empty / whitespace: `0ms`
/// * bare trigger (`cb`, `cb `, `gh `, `gpt`): `0ms`, even when the manifest delay is higher
/// * local synchronous / in-memory routes (`Apps`, `Calculator` including `=2+2`, `System`,
///   `Marks` `mk`/`'`, `Dir Browse` `~/`/`/`, `Clipboard` `cb`, `Buffer` `buf`, web templates,
///   `debounce_ms == 0` plugins, and global queries): `0ms`
/// * async / remote / subprocess queries (`f <terms>` or plugins with `debounce_ms > 0`
///   and non-empty arguments): `max(BASE_INPUT_DEBOUNCE, manifest debounce_ms)`
pub(super) fn debounce_delay_for_query(query: &str, triggers: &[PluginTriggerMeta]) -> Duration {
    let trimmed = query.trim();
    if trimmed.is_empty() || is_local_instant_prefix(trimmed) {
        return Duration::ZERO;
    }
    let (keyword, rest) = split_keyword(trimmed);
    if let Some(meta) = matching_trigger(keyword, triggers) {
        return delay_for_trigger(rest, meta.debounce_ms);
    }
    if keyword.eq_ignore_ascii_case("f") && !rest.is_empty() {
        return BASE_INPUT_DEBOUNCE;
    }
    Duration::ZERO
}

/// Cancels the previous debounce wait and returns a permit tied to `parent`.
///
/// `parent` should be the runtime scope token so shutdown cancels the sleep immediately.
pub(super) fn supersede_debounce(
    slot: &Mutex<Option<CancellationToken>>,
    parent: &CancellationToken,
    generation: u64,
) -> DebouncePermit {
    let cancel = parent.child_token();
    let mut active = slot.lock().expect("search debounce cancel mutex poisoned");
    if let Some(previous) = active.replace(cancel.clone()) {
        previous.cancel();
    }
    DebouncePermit { generation, cancel }
}

/// Sleeps for `delay`, then runs `search` only if this permit is still current.
///
/// Returns `None` without calling `search` when a newer keystroke cancelled the wait or
/// the generation moved on (bootstrap, summon, reload).
pub(super) async fn commit_after_debounce<T, F, Fut>(
    delay: Duration,
    permit: DebouncePermit,
    latest_generation: impl Fn() -> u64,
    search: F,
) -> Option<T>
where
    F: FnOnce() -> Fut,
    Fut: Future<Output = T>,
{
    if !wait_for_debounce(delay, &permit.cancel).await {
        return None;
    }
    if !permit_is_live(&permit, latest_generation()) {
        return None;
    }
    let value = search().await;
    if !permit_is_live(&permit, latest_generation()) {
        return None;
    }
    Some(value)
}

fn is_local_instant_prefix(trimmed: &str) -> bool {
    trimmed.starts_with('=')
        || trimmed.starts_with('\'')
        || spark_core::files::is_path_browse_query(trimmed)
}

fn delay_for_trigger(rest: &str, debounce_ms: u64) -> Duration {
    if rest.is_empty() || debounce_ms == 0 {
        Duration::ZERO
    } else {
        Duration::from_millis(debounce_ms).max(BASE_INPUT_DEBOUNCE)
    }
}

fn matching_trigger<'a>(
    keyword: &str,
    triggers: &'a [PluginTriggerMeta],
) -> Option<&'a PluginTriggerMeta> {
    triggers
        .iter()
        .find(|meta| meta.trigger.eq_ignore_ascii_case(keyword))
}

fn split_keyword(input: &str) -> (&str, &str) {
    match input.split_once(char::is_whitespace) {
        Some((keyword, rest)) => (keyword, rest.trim()),
        None => (input, ""),
    }
}

fn permit_is_live(permit: &DebouncePermit, latest_generation: u64) -> bool {
    !permit.cancel.is_cancelled() && latest_generation == permit.generation
}

async fn wait_for_debounce(delay: Duration, cancel: &CancellationToken) -> bool {
    if cancel.is_cancelled() {
        return false;
    }
    if delay.is_zero() {
        return !cancel.is_cancelled();
    }
    tokio::select! {
        biased;
        _ = cancel.cancelled() => false,
        _ = tokio::time::sleep(delay) => !cancel.is_cancelled(),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
    use std::sync::{Arc, Mutex};

    use super::*;

    fn trigger(keyword: &str, debounce_ms: u64) -> PluginTriggerMeta {
        PluginTriggerMeta {
            plugin_id: keyword.to_string(),
            name: keyword.to_string(),
            trigger: keyword.to_string(),
            icon_key: String::new(),
            accent_hex: String::new(),
            placeholder: String::new(),
            debounce_ms,
        }
    }

    fn sample_triggers() -> Vec<PluginTriggerMeta> {
        vec![
            trigger("gh", 180),
            trigger("tr", 220),
            trigger("bw", 120),
            trigger("ts", 80),
            trigger("kill", 80),
            trigger("gpt", 0),
            trigger("ai", 0),
            trigger("claude", 0),
            trigger("grok", 0),
            trigger("gemini", 0),
            trigger("pplx", 0),
            trigger("dev", 0),
            trigger("em", 0),
        ]
    }

    fn delay_ms(query: &str) -> u128 {
        debounce_delay_for_query(query, &sample_triggers()).as_millis()
    }

    #[test]
    fn local_in_memory_routes_are_zero_ms_while_async_plugins_keep_debounce() {
        let base = BASE_INPUT_DEBOUNCE.as_millis();
        assert_eq!(base, 90);

        // Empty & bare triggers: 0ms
        for instant in [
            "", "   ", "cb", "cb ", "  CB   ", "gh", "gh ", "GH  ", "gpt", "gpt ", "ai ", "gg",
            "gg ",
        ] {
            assert_eq!(delay_ms(instant), 0, "{instant}");
        }

        // Local synchronous / in-memory searches: 0ms
        for local in [
            "n",
            "no",
            "notes",
            "wc",
            "wx",
            "airpods",
            "=2+2",
            "= 10 km to miles",
            "2+2",
            "sqrt(144)",
            "sleep",
            "spark settings",
            "spark help",
            "mk",
            "mk a",
            "'",
            "'a",
            "~/",
            "~/Desktop",
            "/tmp/spark",
            "C:/Windows",
            "cb secret",
            "buf",
            "buf report",
            "GG rust async",
            "gpt hello",
            "ai hello",
            "claude hello",
            "dev tools",
            "em smile",
        ] {
            assert_eq!(delay_ms(local), 0, "local query `{local}` must be 0ms");
        }

        // Subprocess file search & async/remote/subprocess plugins: 90..=220ms+
        assert_eq!(delay_ms("f report"), base);
        assert_eq!(delay_ms("f my notes"), base);
        assert_eq!(delay_ms("gh tokio"), 180);
        assert_eq!(delay_ms("GH Tokio"), 180);
        assert_eq!(delay_ms("tr hello"), 220);
        assert_eq!(delay_ms("TR  hello"), 220);
        assert_eq!(delay_ms("bw vault"), 120);
        assert_eq!(
            delay_ms("ts host"),
            base,
            "80ms subprocess manifest stays at the 90ms base floor"
        );
        assert_eq!(delay_ms("kill firefox"), base);
    }

    #[test]
    fn plugin_manifest_overrides_builtin_keyword_delay() {
        let triggers = vec![trigger("gg", 300), trigger("gh", 180)];
        assert_eq!(
            debounce_delay_for_query("gg ", &triggers),
            Duration::ZERO,
            "entering the trigger is still instant"
        );
        assert_eq!(
            debounce_delay_for_query("gg rust", &triggers),
            Duration::from_millis(300)
        );
        assert_eq!(
            debounce_delay_for_query("gh tokio", &triggers),
            Duration::from_millis(180)
        );
    }

    #[tokio::test(flavor = "current_thread")]
    async fn zero_ms_local_query_runs_immediately_without_timer_sleep() {
        let parent = CancellationToken::new();
        let slot = Mutex::new(None);
        let permit = supersede_debounce(&slot, &parent, 1);
        let delay = debounce_delay_for_query("=2+2", &sample_triggers());
        assert!(delay.is_zero());
        let started = std::time::Instant::now();
        let value = commit_after_debounce(delay, permit, || 1, || async { 4_u32 }).await;
        assert_eq!(value, Some(4));
        assert!(started.elapsed() < Duration::from_millis(25));
    }

    #[tokio::test(flavor = "current_thread")]
    async fn superseded_permits_skip_search_and_only_the_latest_runs() {
        let parent = CancellationToken::new();
        let slot = Mutex::new(None);
        let generation = AtomicU64::new(0);
        let mut permits = Vec::new();
        for _ in 0..4 {
            let current = generation.fetch_add(1, Ordering::AcqRel) + 1;
            permits.push(supersede_debounce(&slot, &parent, current));
        }

        let generation = Arc::new(generation);
        let executed = Arc::new(Mutex::new(Vec::new()));
        let mut handles = Vec::new();
        for permit in permits {
            let generation = Arc::clone(&generation);
            let executed = Arc::clone(&executed);
            let id = permit.generation;
            handles.push(tokio::spawn(async move {
                commit_after_debounce(
                    Duration::from_millis(40),
                    permit,
                    || generation.load(Ordering::Acquire),
                    || {
                        let executed = Arc::clone(&executed);
                        async move {
                            executed.lock().expect("executed ids").push(id);
                            id
                        }
                    },
                )
                .await
            }));
        }

        let started = std::time::Instant::now();
        let mut outcomes = Vec::new();
        for handle in handles {
            outcomes.push(handle.await.expect("debounce task"));
        }
        assert!(started.elapsed() >= Duration::from_millis(30));
        assert_eq!(outcomes, vec![None, None, None, Some(4)]);
        assert_eq!(*executed.lock().expect("executed ids"), vec![4]);
    }

    #[tokio::test(flavor = "current_thread")]
    async fn cancelling_during_the_wait_never_runs_search() {
        let parent = CancellationToken::new();
        let slot = Mutex::new(None);
        let permit = supersede_debounce(&slot, &parent, 1);
        let executed = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&executed);
        let task = tokio::spawn(async move {
            commit_after_debounce(
                Duration::from_secs(30),
                permit,
                || 1,
                || async move {
                    flag.store(true, Ordering::SeqCst);
                },
            )
            .await
        });
        tokio::task::yield_now().await;
        let _replacement = supersede_debounce(&slot, &parent, 2);
        let outcome = tokio::time::timeout(Duration::from_secs(1), task)
            .await
            .expect("cancelled debounce must not sleep out the full delay")
            .expect("debounce task");
        assert!(outcome.is_none());
        assert!(!executed.load(Ordering::SeqCst));
    }

    #[tokio::test(flavor = "current_thread")]
    async fn stale_generation_after_the_wait_skips_search() {
        let parent = CancellationToken::new();
        let slot = Mutex::new(None);
        let permit = supersede_debounce(&slot, &parent, 1);
        let generation = AtomicU64::new(2);
        let executed = AtomicBool::new(false);
        let outcome = commit_after_debounce(
            Duration::ZERO,
            permit,
            || generation.load(Ordering::Acquire),
            || async {
                executed.store(true, Ordering::SeqCst);
            },
        )
        .await;
        assert!(outcome.is_none());
        assert!(!executed.load(Ordering::SeqCst));
    }

    #[tokio::test(flavor = "current_thread")]
    async fn parent_cancellation_aborts_debounce_without_search() {
        let parent = CancellationToken::new();
        let slot = Mutex::new(None);
        let permit = supersede_debounce(&slot, &parent, 1);
        let executed = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&executed);
        let task = tokio::spawn(async move {
            commit_after_debounce(
                Duration::from_secs(30),
                permit,
                || 1,
                || async move {
                    flag.store(true, Ordering::SeqCst);
                },
            )
            .await
        });
        tokio::task::yield_now().await;
        parent.cancel();
        let outcome = tokio::time::timeout(Duration::from_secs(1), task)
            .await
            .expect("scope cancellation must abort the debounce sleep")
            .expect("debounce task");
        assert!(outcome.is_none());
        assert!(!executed.load(Ordering::SeqCst));
    }
}
