//! Gate 2: Inline Ghost Autosuggestion & Reverse History (`Ctrl+R`) `< 500 µs` (`p99`) budget.

use std::time::Duration;

use spark_core::{
    AutosuggestEngine, HistoryMatchKind, HistoryNavigator, QueryHistoryStore, search_history,
};

use crate::fixtures::{FIXED_NOW_MS, seed_query_history};
use crate::metrics::{
    BenchClock, LatencyStats, acquire_bench_lock, measure_allocs, measure_ci_resilient,
    profile_label,
};

fn assert_valid_utf8_spans(query_text: &str, ranges: &[(usize, usize)]) {
    let mut prev_end = 0_usize;
    for &(start, end) in ranges {
        assert!(start <= end, "inverted span ({start}, {end})");
        assert!(
            prev_end <= start,
            "overlapping spans: prev_end={prev_end} > start={start}"
        );
        assert!(
            query_text.is_char_boundary(start) && query_text.is_char_boundary(end),
            "non-UTF8 char boundary span ({start}, {end}) in `{query_text}`"
        );
        let slice = &query_text[start..end];
        assert!(!slice.is_empty() || start == end);
        prev_end = end;
    }
}

fn verify_unicode_edge_cases_zero_panics(store: &QueryHistoryStore) {
    // Seed tricky multi-byte Unicode case-folding, ZWJ emoji, and CJK entries.
    store.record_at("İSTANBUL release checklist", None, FIXED_NOW_MS + 10);
    store.record_at("straße metric gateway", None, FIXED_NOW_MS + 20);
    store.record_at("👨‍👩‍👧‍👦🚀 family emoji deploy", None, FIXED_NOW_MS + 30);
    store.record_at("微信开发者工具 — 性能网关", None, FIXED_NOW_MS + 40);

    let edge_queries = [
        "",
        "   ",
        "\t\n",
        "s",
        "SaFaRi",
        "微信",
        "微信开",
        "飞书",
        "🚀",
        "🚀👨‍👩‍👧‍👦",
        "👨‍👩‍👧‍👦",
        "🧪🔬",
        "İ",
        "İs",
        "ist",
        "straße",
        "STRASSE",
        "rG fN",
        "128*42",
        "nonexistent_zzz_query_9999",
    ];

    let mut nav = HistoryNavigator::new();
    for &q in &edge_queries {
        let suggestion = AutosuggestEngine::suggest_at(q, store, FIXED_NOW_MS + 100);
        if q.trim().is_empty() {
            assert!(
                suggestion.is_none(),
                "empty/whitespace prefix `{q:?}` must never autosuggest"
            );
        } else if let Some(hit) = &suggestion {
            assert!(
                hit.full_query.starts_with(q),
                "full_query `{}` must preserve exact typed prefix `{q}`",
                hit.full_query
            );
            assert!(!hit.ghost_suffix.is_empty());
            let stepped = hit.accept_next_word(q);
            assert!(stepped.starts_with(q) && stepped.len() > q.len());
            let accepted = hit.accept_full(q);
            assert_eq!(accepted, hit.full_query);
        }

        let hits = search_history(store, q, 25);
        assert!(hits.len() <= 25);
        for pair in hits.windows(2) {
            assert!(
                pair[0].match_kind >= pair[1].match_kind,
                "Ctrl+R match tier inversion on `{q}`: {:?} before {:?}",
                pair[0].match_kind,
                pair[1].match_kind
            );
        }
        for hit in &hits {
            assert_valid_utf8_spans(&hit.entry.query, &hit.match_ranges);
        }

        let _ = nav.step_older(q, store);
        let _ = nav.step_newer(store);
        nav.reset();
    }

    let prefix_hits = search_history(store, "SaFaRi", 10);
    assert!(!prefix_hits.is_empty());
    assert_eq!(prefix_hits[0].match_kind, HistoryMatchKind::Prefix);
}

#[test]
fn gate2_autosuggest_and_reverse_history_1000_entries_under_500us_p99() {
    let _serial = acquire_bench_lock();

    // Seed 996 base rows + 4 Unicode edge-case rows = exact 1,000 entries.
    let store = seed_query_history(996);
    verify_unicode_edge_cases_zero_panics(&store);
    assert_eq!(
        store.len(),
        1_000,
        "Gate 2 must benchmark against 1,000 history entries"
    );

    let bench_queries: &[&str] = &[
        "s",
        "sa",
        "SaFa",
        "safari reading",
        "微",
        "微信",
        "微信开发者",
        "飞书云",
        "rg",
        "rG fN",
        "128*",
        "🚀",
        "🚀👨‍👩‍👧‍👦",
        "🧪🔬 cargo",
        "f quarterly",
        "gg rust",
        "straße",
        "İs",
        "   ",
        "",
    ];

    // Warm up once before timing.
    for &q in bench_queries {
        let _ = std::hint::black_box(AutosuggestEngine::suggest(q, &store));
        let _ = std::hint::black_box(search_history(&store, q, 20));
    }

    // Release strictly enforces `< 500 µs` p99 across 1,000 entries; debug allows unoptimized
    // `opt-level = 0` headroom while still catching O(N^2) regressions or unintended blocking.
    let suggest_p99_budget_us = if cfg!(debug_assertions) {
        4_500.0
    } else {
        500.0
    };
    let slice_p99_budget_us = if cfg!(debug_assertions) {
        2_000.0
    } else {
        500.0
    };
    let history_p99_budget_us = if cfg!(debug_assertions) {
        12_000.0
    } else {
        500.0
    };

    let iterations = 200_usize;
    let snapshot = store.snapshot();
    assert_eq!(snapshot.len(), 1_000);

    let (suggest_stats, suggest_allocs, ()) = measure_ci_resilient(suggest_p99_budget_us, || {
        let mut samples = Vec::with_capacity(iterations);
        let (_, allocs) = measure_allocs(|| {
            for step in 0..iterations {
                let q = bench_queries[step % bench_queries.len()];
                let t0 = BenchClock::now();
                let res = AutosuggestEngine::suggest(q, &store);
                samples.push(t0.elapsed());
                std::hint::black_box(res);
            }
        });
        (LatencyStats::from_durations(samples), allocs, ())
    });

    let (slice_stats, slice_allocs, ()) = measure_ci_resilient(slice_p99_budget_us, || {
        let mut samples = Vec::with_capacity(iterations);
        let (_, allocs) = measure_allocs(|| {
            for step in 0..iterations {
                let q = bench_queries[step % bench_queries.len()];
                let t0 = BenchClock::now();
                let res = AutosuggestEngine::suggest_in_entries(q, &snapshot, FIXED_NOW_MS + 100);
                samples.push(t0.elapsed());
                std::hint::black_box(res);
            }
        });
        (LatencyStats::from_durations(samples), allocs, ())
    });

    let (history_stats, history_allocs, ()) = measure_ci_resilient(history_p99_budget_us, || {
        let mut samples = Vec::with_capacity(iterations);
        let (_, allocs) = measure_allocs(|| {
            for step in 0..iterations {
                let q = bench_queries[step % bench_queries.len()];
                let t0 = BenchClock::now();
                let hits = search_history(&store, q, 20);
                let elapsed: Duration = t0.elapsed();
                samples.push(elapsed);
                std::hint::black_box(hits);
            }
        });
        (LatencyStats::from_durations(samples), allocs, ())
    });

    eprintln!(
        "[PERF_GATE][gate2::autosuggest] profile={} entries=1000 queries={} \
         store_p50_us={:.1} store_p95_us={:.1} store_p99_us={:.1} store_max_us={:.1} \
         slice_p50_us={:.1} slice_p99_us={:.1} allocs_per_op={:.1} bytes_per_op={:.0} net_live_B={}",
        profile_label(),
        suggest_stats.count,
        suggest_stats.p50_us,
        suggest_stats.p95_us,
        suggest_stats.p99_us,
        suggest_stats.max_us,
        slice_stats.p50_us,
        slice_stats.p99_us,
        suggest_allocs.alloc_calls as f64 / iterations as f64,
        suggest_allocs.alloc_bytes as f64 / iterations as f64,
        suggest_allocs.net_live_bytes,
    );
    eprintln!(
        "[PERF_GATE][gate2::ctrl_r_history] profile={} entries=1000 queries={} \
         p50_us={:.1} p95_us={:.1} p99_us={:.1} max_us={:.1} mean_us={:.1} \
         allocs_per_op={:.1} bytes_per_op={:.0} net_live_B={}",
        profile_label(),
        history_stats.count,
        history_stats.p50_us,
        history_stats.p95_us,
        history_stats.p99_us,
        history_stats.max_us,
        history_stats.mean_us,
        history_allocs.alloc_calls as f64 / iterations as f64,
        history_allocs.alloc_bytes as f64 / iterations as f64,
        history_allocs.net_live_bytes,
    );

    assert!(
        suggest_stats.p99_us < suggest_p99_budget_us,
        "AutosuggestEngine::suggest p99 {:.1} µs exceeded {:.1} µs budget",
        suggest_stats.p99_us,
        suggest_p99_budget_us
    );
    assert!(
        slice_stats.p99_us < slice_p99_budget_us,
        "AutosuggestEngine::suggest_in_entries p99 {:.1} µs exceeded {:.1} µs budget",
        slice_stats.p99_us,
        slice_p99_budget_us
    );
    assert!(
        history_stats.p99_us < history_p99_budget_us,
        "search_history (Ctrl+R) p99 {:.1} µs exceeded {:.1} µs budget",
        history_stats.p99_us,
        history_p99_budget_us
    );
    assert_eq!(
        slice_allocs.net_live_bytes, 0,
        "AutosuggestEngine::suggest_in_entries leaked {} live bytes",
        slice_allocs.net_live_bytes
    );
}
