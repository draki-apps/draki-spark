use std::borrow::Cow;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use spark_core::{ItemAction, ItemControl, ItemKind, QueryContext, SearchItem};
use tokio_util::sync::CancellationToken;

use super::fs::shorten_path_with_home;
use super::{
    Cache, CommandOutput, DEFAULT_QUERY_LIMIT, ItemDraft, Scorer, ShellCommand, blocking,
    cmp_ascii_case_insensitive, command_error, contains_ascii_case_insensitive, draft_item,
    draft_item_with_control, effective_limit, finalize, find_executable, is_executable, lock,
    named, named_with_icon, normalized_trigger, outcome, run_command, search_text,
    slice_utf8_prefix, sort_items, spawn_detached, truncate_bytes, truncate_chars,
    truncate_chars_cow, write_atomic,
};

#[test]
fn utf8_char_truncation_handles_zero_ascii_cjk_and_zwj_emoji_without_panic() {
    assert_eq!(truncate_chars("", 0), "");
    assert_eq!(truncate_chars("hello", 0), "");
    assert_eq!(truncate_chars("你好世界", 0), "");
    assert!(matches!(
        truncate_chars_cow("short", 5),
        Cow::Borrowed("short")
    ));
    assert!(matches!(
        truncate_chars_cow("你好", 2),
        Cow::Borrowed("你好")
    ));

    // Boundary max_chars = 1 on multi-byte inputs.
    assert_eq!(truncate_chars("你", 1), "你");
    assert_eq!(truncate_chars("你好", 1), "…");
    assert_eq!(truncate_chars("🚀", 1), "🚀");
    assert_eq!(truncate_chars("🚀🎉", 1), "…");

    // Mixed CJK + ZWJ family emoji + accents.
    let rich = "Spark启动器👨‍👩‍👧‍👦 café";
    let total_chars = rich.chars().count();
    for max in 0..=(total_chars + 3) {
        let cow = truncate_chars_cow(rich, max);
        let out_count = cow.chars().count();
        assert!(
            out_count <= max,
            "max={max} produced {out_count} chars: {cow}"
        );
        if max >= total_chars {
            assert!(
                matches!(cow, Cow::Borrowed(_)),
                "should borrow when fitting max={max}"
            );
            assert_eq!(cow.as_ref(), rich);
        } else if max == 0 {
            assert_eq!(cow.as_ref(), "");
        } else {
            assert!(cow.ends_with('…'));
            assert_eq!(out_count, max);
        }
    }
}

#[test]
fn utf8_byte_slicing_and_byte_truncation_never_split_codepoints() {
    let sample = "中A🚀é界👨‍👩‍👧";
    for budget in 0..=(sample.len() + 5) {
        let sliced = slice_utf8_prefix(sample, budget);
        assert!(sliced.len() <= budget);
        assert!(sample.starts_with(sliced));

        let truncated = truncate_bytes(sample, budget);
        assert!(
            truncated.len() <= budget,
            "budget={budget} exceeded by len={}: {truncated}",
            truncated.len()
        );
        if budget >= sample.len() {
            assert!(matches!(truncated, Cow::Borrowed(_)));
            assert_eq!(truncated.as_ref(), sample);
        } else if budget >= '…'.len_utf8() {
            assert!(truncated.ends_with('…'));
        }
    }
}

#[test]
fn oversized_utf8_truncation_short_circuits_cleanly() {
    let huge = "你好🚀abc".repeat(20_000);
    let shortened = truncate_chars(&huge, 12);
    assert_eq!(shortened.chars().count(), 12);
    assert!(shortened.ends_with('…'));
}

#[test]
fn ascii_case_insensitive_helpers_match_stdlib_on_mixed_utf8() {
    let cases = [
        ("AXMenuItemSeparator", "separator", true),
        ("你好Spark🚀Launcher", "spark🚀launcher", true),
        ("你好Spark🚀Launcher", "SPARK", true),
        ("你好世界", "世界", true),
        ("你好世界", "不存在", false),
        ("short", "longer_needle", false),
        ("anything", "", true),
    ];
    for (haystack, needle, expected) in cases {
        assert_eq!(
            contains_ascii_case_insensitive(haystack, needle),
            expected,
            "haystack={haystack:?} needle={needle:?}"
        );
        assert_eq!(
            contains_ascii_case_insensitive(haystack, needle),
            haystack
                .to_ascii_lowercase()
                .contains(&needle.to_ascii_lowercase())
        );
    }

    let pairs = [
        ("Alpha", "alpha"),
        ("alpha", "Beta"),
        ("中文A", "中文b"),
        ("🚀Z", "🚀a"),
        ("", "a"),
    ];
    for (left, right) in pairs {
        assert_eq!(
            cmp_ascii_case_insensitive(left, right),
            left.to_ascii_lowercase().cmp(&right.to_ascii_lowercase())
        );
    }
}

#[test]
fn item_draft_builders_and_json_round_trip_preserve_all_invariants() {
    let sec = vec![
        named(
            "copy",
            "Copy",
            "⌘C",
            ItemAction::CopyText {
                text: "你好".to_owned(),
            },
        ),
        named_with_icon(
            "paste",
            "Paste",
            "⌘V",
            "clipboard",
            ItemAction::PasteText {
                text: "🚀".to_owned(),
            },
        ),
    ];
    let control = ItemControl::Toggle {
        checked: true,
        action: ItemAction::RunSystemCommand {
            command_id: "dark-mode".to_owned(),
        },
    };
    let built = ItemDraft::new(
        "plugin:notes:1",
        "会议纪要 🚀",
        "刚刚更新",
        ItemKind::Plugin,
        ItemAction::ExecutePlugin {
            plugin_id: "quick-notes".to_owned(),
            action_id: "open".to_owned(),
            payload: "{\"id\":1}".to_owned(),
        },
    )
    .with_icon_key("note")
    .with_path("~/notes/1.md")
    .with_preview_text("# 标题\n正文")
    .with_badge("Note")
    .with_score(420)
    .with_secondary(sec.clone())
    .build_with_control(Some(control.clone()));

    let literal = draft_item_with_control(
        ItemDraft {
            id: "plugin:notes:1".to_owned(),
            title: "会议纪要 🚀".to_owned(),
            subtitle: "刚刚更新".to_owned(),
            kind: ItemKind::Plugin,
            icon_key: "note".to_owned(),
            path: Some("~/notes/1.md".to_owned()),
            preview_text: Some("# 标题\n正文".to_owned()),
            badge: Some("Note".to_owned()),
            score: 420,
            primary: ItemAction::ExecutePlugin {
                plugin_id: "quick-notes".to_owned(),
                action_id: "open".to_owned(),
                payload: "{\"id\":1}".to_owned(),
            },
            secondary: sec,
        },
        Some(control),
    );
    assert_eq!(built, literal);
    assert_eq!(built.secondary_actions[0].icon_key, None);
    assert_eq!(
        built.secondary_actions[1].icon_key.as_deref(),
        Some("clipboard")
    );

    let encoded = serde_json::to_string(&built).unwrap();
    let decoded: SearchItem = serde_json::from_str(&encoded).unwrap();
    assert_eq!(decoded, built);

    let act_outcome = outcome("已复制 ✓", true);
    assert!(act_outcome.close_launcher);
    assert_eq!(act_outcome.toast.as_deref(), Some("已复制 ✓"));
}

#[test]
fn scorer_trigger_search_text_and_finalize_sort_deterministically() {
    let triggered = QueryContext {
        generation: 1,
        raw_query: "gh spark".to_owned(),
        trigger: Some(" gh ".to_owned()),
        terms: "  spark  ".to_owned(),
        limit: 0,
    };
    assert_eq!(normalized_trigger(&triggered), Some("gh"));
    assert_eq!(search_text(&triggered), "spark");
    assert_eq!(effective_limit(triggered.limit), DEFAULT_QUERY_LIMIT);
    assert_eq!(effective_limit(7), 7);

    let blank_trigger = QueryContext {
        generation: 2,
        raw_query: "  你好  ".to_owned(),
        trigger: Some("   ".to_owned()),
        terms: String::new(),
        limit: 10,
    };
    assert_eq!(normalized_trigger(&blank_trigger), None);
    assert_eq!(search_text(&blank_trigger), "你好");

    let mut empty_scorer = Scorer::new("   ");
    assert_eq!(empty_scorer.score(&["anything"]), Some(1));

    let mut cjk_scorer = Scorer::new("启动");
    assert!(cjk_scorer.score(&["", "Spark 启动器 🚀"]).unwrap_or(0) > 0);
    assert_eq!(cjk_scorer.score(&["completely unrelated"]), None);

    let mk_item = |id: &str, title: &str, score: i64| -> SearchItem {
        draft_item(
            ItemDraft::new(
                id,
                title,
                "",
                ItemKind::Plugin,
                ItemAction::CopyText {
                    text: id.to_owned(),
                },
            )
            .with_score(score),
        )
    };
    let items = vec![
        mk_item("b", "zebra", 10),
        mk_item("c", "Alpha", 10),
        mk_item("a", "alpha", 10),
        mk_item("top", "Top", 99),
    ];
    let mut all = items.clone();
    sort_items(&mut all);
    let ids: Vec<&str> = all.iter().map(|item| item.id.as_str()).collect();
    assert_eq!(ids, vec!["top", "a", "c", "b"]);

    let capped = finalize(items, 2);
    assert_eq!(capped.len(), 2);
    assert_eq!(capped[0].id, "top");
    assert_eq!(capped[1].id, "a");
}

#[test]
fn poisoned_mutex_recovers_without_panic_and_cache_evicts_expired_entries() {
    let shared = Arc::new(Mutex::new(vec![1, 2]));
    let poisoned_clone = Arc::clone(&shared);
    let _ = std::thread::spawn(move || {
        let mut guard = poisoned_clone.lock().unwrap();
        guard.push(3);
        panic!("simulate worker panic");
    })
    .join();
    assert!(shared.is_poisoned());
    let recovered = lock(&shared);
    assert_eq!(*recovered, vec![1, 2, 3]);
    drop(recovered);

    let zero_cache = Cache::new(Duration::ZERO);
    assert_eq!(zero_cache.ttl(), Duration::ZERO);
    zero_cache.set("ephemeral");
    assert_eq!(zero_cache.get(), None);

    let ttl_cache = Cache::new(Duration::from_millis(25));
    ttl_cache.set("value".to_owned());
    assert_eq!(ttl_cache.get().as_deref(), Some("value"));
    std::thread::sleep(Duration::from_millis(40));
    assert_eq!(ttl_cache.get(), None);
    ttl_cache.set("fresh".to_owned());
    ttl_cache.clear();
    assert_eq!(ttl_cache.get(), None);
}

#[test]
fn write_atomic_handles_concurrent_writes_and_shorten_path_guards_roots() {
    assert!(write_atomic(Path::new(""), b"x").is_err());

    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("nested/state/config.json");
    let handles: Vec<_> = (0..8)
        .map(|idx| {
            let path = target.clone();
            std::thread::spawn(move || {
                let payload = format!("{{\"worker\":{idx},\"note\":\"你好🚀\"}}");
                write_atomic(&path, payload.as_bytes()).unwrap();
            })
        })
        .collect();
    for handle in handles {
        handle.join().unwrap();
    }
    let final_text = std::fs::read_to_string(&target).unwrap();
    let parsed: serde_json::Value = serde_json::from_str(&final_text).unwrap();
    assert!(parsed.get("worker").is_some());

    // Ensure no leftover `.tmp` files remain in parent directory.
    let entries: Vec<_> = std::fs::read_dir(target.parent().unwrap())
        .unwrap()
        .filter_map(Result::ok)
        .collect();
    assert_eq!(entries.len(), 1);

    let fake_home = dir.path().join("acct");
    assert_eq!(shorten_path_with_home(&fake_home, Some(&fake_home)), "~");
    assert_eq!(
        shorten_path_with_home(&fake_home.join("docs/notes.md"), Some(&fake_home)),
        "~/docs/notes.md"
    );
    assert_eq!(
        shorten_path_with_home(Path::new("relative/file.txt"), Some(Path::new(""))),
        "relative/file.txt"
    );
    assert_eq!(
        shorten_path_with_home(Path::new("/etc/hosts"), Some(Path::new("/"))),
        "/etc/hosts"
    );
}

#[tokio::test]
async fn process_helpers_validate_inputs_respect_cancellation_and_format_errors() {
    let err = command_error(
        "git-mock",
        &CommandOutput {
            ok: false,
            stdout: String::new(),
            stderr: format!("  致命错误🚀: {}  ", "x".repeat(300)),
        },
    );
    let msg = err.to_string();
    assert!(msg.starts_with("git-mock exited with an error: 致命错误🚀:"));
    assert!(msg.ends_with('…'));

    let pre_cancelled = CancellationToken::new();
    pre_cancelled.cancel();
    let cmd = ShellCommand::new("echo", ["hello"]);
    assert!(run_command(&cmd, &pre_cancelled).await.is_err());
    assert!(spawn_detached(&cmd, &pre_cancelled).await.is_err());
    assert_eq!(blocking(&pre_cancelled, || 42).await, None);

    let active = CancellationToken::new();
    assert_eq!(blocking(&active, || 7 * 6).await, Some(42));
    assert!(
        run_command(&ShellCommand::new("   ", ["a"]), &active)
            .await
            .is_err()
    );
    assert!(
        run_command(&ShellCommand::new("echo\0bad", ["a"]), &active)
            .await
            .is_err()
    );
    assert!(
        run_command(&ShellCommand::new("echo", ["a\0b"]), &active)
            .await
            .is_err()
    );

    assert!(!is_executable(Path::new("")));
    assert_eq!(find_executable(&["", "   "], &[], &[]), None);
}
