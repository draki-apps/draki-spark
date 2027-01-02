//! Keystroke debounce for launcher search.

use std::future::Future;
use std::sync::Mutex;
use std::time::Duration;

use spark_core::PluginTriggerMeta;
use tokio_util::sync::CancellationToken;

/// Minimum debounce floor applied ONLY to async / remote / subprocess queries.
pub const BASE_INPUT_DEBOUNCE: Duration = Duration::from_millis(90);

/// Upper clamp protecting `tokio::time::sleep` against corrupt manifest `debounce_ms` values.
const MAX_INPUT_DEBOUNCE: Duration = Duration::from_secs(5);

pub(super) struct DebouncePermit {
    pub(super) generation: u64,
    pub(super) cancel: CancellationToken,
}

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

pub(in crate::runtime_bridge) fn tier2_debounce_delay_for_query(
    query: &str,
    triggers: &[PluginTriggerMeta],
    tier1_painted: bool,
) -> Duration {
    let base = debounce_delay_for_query(query, triggers);
    if tier1_painted && base.is_zero() {
        BASE_INPUT_DEBOUNCE
    } else {
        base
    }
}

pub(super) fn supersede_debounce(
    slot: &Mutex<Option<CancellationToken>>,
    parent: &CancellationToken,
    generation: u64,
) -> DebouncePermit {
    let cancel = parent.child_token();
    let previous = slot
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .replace(cancel.clone());
    if let Some(previous) = previous {
        previous.cancel();
    }
    DebouncePermit { generation, cancel }
}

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
    if !wait_for_debounce(delay, &permit.cancel).await
        || !permit_is_live(&permit, latest_generation())
    {
        return None;
    }
    let value = search().await;
    permit_is_live(&permit, latest_generation()).then_some(value)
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
        Duration::from_millis(debounce_ms).clamp(BASE_INPUT_DEBOUNCE, MAX_INPUT_DEBOUNCE)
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
    input
        .split_once(char::is_whitespace)
        .map_or((input, ""), |(k, rest)| (k, rest.trim()))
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
        [
            ("gh", 180),
            ("tr", 220),
            ("bw", 120),
            ("ts", 80),
            ("kill", 80),
            ("gpt", 0),
            ("ai", 0),
            ("claude", 0),
            ("grok", 0),
            ("gemini", 0),
            ("pplx", 0),
            ("dev", 0),
            ("em", 0),
        ]
        .into_iter()
        .map(|(k, ms)| trigger(k, ms))
        .collect()
    }

    fn delay_ms(query: &str) -> u128 {
        debounce_delay_for_query(query, &sample_triggers()).as_millis()
    }

    #[test]
    fn local_in_memory_routes_are_zero_ms_while_async_plugins_keep_debounce() {
        let triggers = sample_triggers();
        let base = BASE_INPUT_DEBOUNCE.as_millis();
        assert_eq!(base, 90);
        const INSTANT: &str = "|\
            |   |cb|cb |  CB   |gh|gh |GH  |gpt|gpt |ai |gg|gg |n|no|notes|wc|wx|airpods|\
            =2+2|= 10 km to miles|2+2|sqrt(144)|sleep|spark settings|spark help|mk|mk a|\
            '|'a|~/|~/Desktop|/tmp/spark|C:/Windows|cb secret|buf|buf report|\
            GG rust async|gpt hello|ai hello|claude hello|dev tools|em smile";
        for instant in INSTANT.split('|') {
            assert_eq!(delay_ms(instant), 0, "local query `{instant}` must be 0ms");
        }
        assert_eq!(
            tier2_debounce_delay_for_query("notes", &triggers, true),
            BASE_INPUT_DEBOUNCE
        );
        assert_eq!(
            tier2_debounce_delay_for_query("cb secret", &triggers, false),
            Duration::ZERO
        );
        assert_eq!(
            tier2_debounce_delay_for_query("gh tokio", &triggers, true).as_millis(),
            180
        );
        for (q, expected) in [
            ("f report", base),
            ("f my notes", base),
            ("gh tokio", 180),
            ("GH Tokio", 180),
            ("tr hello", 220),
            ("TR  hello", 220),
            ("bw vault", 120),
            ("ts host", base),
            ("kill firefox", base),
        ] {
            assert_eq!(delay_ms(q), expected, "{q}");
        }
    }

    #[test]
    fn plugin_manifest_overrides_builtin_keyword_delay() {
        let triggers = vec![trigger("gg", 300), trigger("gh", 180)];
        assert_eq!(debounce_delay_for_query("gg ", &triggers), Duration::ZERO);
        assert_eq!(
            debounce_delay_for_query("gg rust", &triggers).as_millis(),
            300
        );
        assert_eq!(
            debounce_delay_for_query("gh tokio", &triggers).as_millis(),
            180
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
        let generation = Arc::new(AtomicU64::new(0));
        let permits: Vec<_> = (0..4)
            .map(|_| {
                let current = generation.fetch_add(1, Ordering::AcqRel) + 1;
                supersede_debounce(&slot, &parent, current)
            })
            .collect();
        let executed = Arc::new(Mutex::new(Vec::new()));
        let handles: Vec<_> = permits
            .into_iter()
            .map(|permit| {
                let (generation, executed, id) = (
                    Arc::clone(&generation),
                    Arc::clone(&executed),
                    permit.generation,
                );
                tokio::spawn(async move {
                    commit_after_debounce(
                        Duration::from_millis(40),
                        permit,
                        || generation.load(Ordering::Acquire),
                        || async move {
                            executed.lock().expect("executed ids").push(id);
                            id
                        },
                    )
                    .await
                })
            })
            .collect();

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
    async fn cancelling_or_parent_cancellation_or_stale_generation_skips_search() {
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
            .expect("cancelled debounce must abort")
            .expect("debounce task");
        assert!(outcome.is_none() && !executed.load(Ordering::SeqCst));

        let stale_permit = supersede_debounce(&slot, &parent, 2);
        let stale_exec = AtomicBool::new(false);
        let stale = commit_after_debounce(
            Duration::ZERO,
            stale_permit,
            || 3,
            || async {
                stale_exec.store(true, Ordering::SeqCst);
            },
        )
        .await;
        assert!(stale.is_none() && !stale_exec.load(Ordering::SeqCst));

        let child_permit = supersede_debounce(&slot, &parent, 4);
        let flag2 = Arc::clone(&executed);
        let task2 = tokio::spawn(async move {
            commit_after_debounce(
                Duration::from_secs(30),
                child_permit,
                || 4,
                || async move {
                    flag2.store(true, Ordering::SeqCst);
                },
            )
            .await
        });
        tokio::task::yield_now().await;
        parent.cancel();
        let out2 = tokio::time::timeout(Duration::from_secs(1), task2)
            .await
            .expect("scope cancel must abort")
            .expect("debounce task");
        assert!(out2.is_none() && !executed.load(Ordering::SeqCst));
    }

    #[test]
    fn poison_recovery_and_extreme_debounce_clamp() {
        let slot = Arc::new(Mutex::new(Some(CancellationToken::new())));
        let slot_bg = Arc::clone(&slot);
        let _ = std::thread::spawn(move || {
            let _guard = slot_bg.lock().unwrap();
            panic!("intentional poison");
        })
        .join();
        assert!(slot.is_poisoned());
        let parent = CancellationToken::new();
        let p1 = supersede_debounce(&slot, &parent, u64::MAX - 1);
        let p2 = supersede_debounce(&slot, &parent, u64::MAX);
        assert!(p1.cancel.is_cancelled() && !p2.cancel.is_cancelled());
        assert!(permit_is_live(&p2, u64::MAX) && !permit_is_live(&p2, u64::MAX - 1));
        assert_eq!(
            debounce_delay_for_query("huge q", &[trigger("huge", u64::MAX)]),
            MAX_INPUT_DEBOUNCE
        );
    }
}
