use spark_plugin_guest::{HostApi, QueryInput};

use super::clock::parse_iso8601;
use super::commands::run_dev;
use super::guest::query_with;

struct ClockHost(u64);

impl HostApi for ClockHost {
    fn now_unix_ms(&self) -> u64 {
        self.0
    }
}

#[test]
fn bidirectional_iso8601_and_unix_timestamp_conversions() {
    assert_eq!(parse_iso8601("1970-01-01T00:00:00Z").unwrap(), (0, 0));
    assert_eq!(
        parse_iso8601("2023-11-14T22:13:20.123Z").unwrap(),
        (1_700_000_000, 1_700_000_000_123)
    );
    assert_eq!(
        parse_iso8601("2023-11-15T06:13:20+08:00").unwrap(),
        (1_700_000_000, 1_700_000_000_000)
    );
    assert_eq!(
        parse_iso8601("2024-02-29").unwrap(),
        (1_709_164_800, 1_709_164_800_000)
    );
    assert!(parse_iso8601("2023-02-29").is_err());

    let hits = run_dev("ts 2023-11-15T06:13:20+08:00", 0, 0, None, 10);
    assert_eq!(hits.len(), 3);
    assert_eq!(hits[0].copy_text, "1700000000");
    assert_eq!(hits[1].copy_text, "1700000000000");
    assert_eq!(hits[2].copy_text, "2023-11-14T22:13:20Z");
}

#[test]
fn json_url_and_uuid_subcommands_work_cleanly() {
    // JSON subcommands: format, minify, validate
    let fmt_only = run_dev(r#"json format {"x":1}"#, 0, 0, None, 5);
    assert_eq!(fmt_only.len(), 1);
    assert_eq!(fmt_only[0].title, "Pretty JSON");

    let min_only = run_dev("json minify {\n  \"x\": 1\n}", 0, 0, None, 5);
    assert_eq!(min_only.len(), 1);
    assert_eq!(min_only[0].title, "Minified JSON");
    assert_eq!(min_only[0].copy_text, r#"{"x":1}"#);

    let val_only = run_dev(r#"json validate [1, 2, 3]"#, 0, 0, None, 5);
    assert_eq!(val_only.len(), 1);
    assert_eq!(val_only[0].title, "Valid JSON");
    assert!(val_only[0].subtitle.contains("array · 3 items"));

    // URL subcommands & percent-escape auto-detection
    let url_enc = run_dev("url encode hello world/1", 0, 0, None, 5);
    assert_eq!(url_enc[0].copy_text, "hello%20world%2F1");

    let url_dec = run_dev("url decode hello%20world%2F1", 0, 0, None, 5);
    assert_eq!(url_dec[0].copy_text, "hello world/1");

    let url_auto = run_dev("url hello%20world", 0, 0, None, 5);
    assert_eq!(url_auto[0].copy_text, "hello world");
    assert_eq!(url_auto[1].copy_text, "hello%2520world");

    // UUID inspect & nil subcommands
    let nil = run_dev("uuid nil", 0, 0, None, 5);
    assert_eq!(nil[0].copy_text, "00000000-0000-0000-0000-000000000000");

    let inspected = run_dev("uuid 550E8400E29B41D4A716446655440000", 0, 0, None, 5);
    assert_eq!(
        inspected[0].copy_text,
        "550e8400-e29b-41d4-a716-446655440000"
    );
    assert!(inspected[0].subtitle.contains("Valid UUID v4"));
}

#[test]
fn alias_and_global_intents_avoid_b64_and_unmatched_noise() {
    let host = ClockHost(1_700_000_000_123);

    // Direct `uuid` alias with empty terms generates UUID v4 immediately.
    let uuid_items = query_with(
        &host,
        QueryInput {
            raw_query: "uuid".into(),
            trigger: Some("uuid".into()),
            terms: String::new(),
            limit: 5,
        },
    )
    .unwrap();
    assert_eq!(uuid_items.len(), 3);
    assert_eq!(uuid_items[0].badge.as_deref(), Some("UUID"));

    // Direct `json` alias validates/formats JSON directly.
    let json_items = query_with(
        &host,
        QueryInput {
            raw_query: r#"json {"ok":true}"#.into(),
            trigger: Some("json".into()),
            terms: r#"{"ok":true}"#.into(),
            limit: 5,
        },
    )
    .unwrap();
    assert_eq!(json_items[0].title, "Pretty JSON");

    // Direct `epoch` alias converts ISO-8601 to Unix epoch.
    let epoch_items = query_with(
        &host,
        QueryInput {
            raw_query: "epoch 2023-11-14T22:13:20Z".into(),
            trigger: Some("epoch".into()),
            terms: "2023-11-14T22:13:20Z".into(),
            limit: 5,
        },
    )
    .unwrap();
    assert_eq!(epoch_items[0].title, "1700000000");

    // Unmatched global queries & global `b64` stay completely quiet (zero noisy collisions!).
    for terms in ["spark nomatch xyzzy!", "safari", "b64 hello", "ts 123"] {
        let global = query_with(
            &host,
            QueryInput {
                raw_query: terms.into(),
                trigger: None,
                terms: terms.into(),
                limit: 5,
            },
        )
        .unwrap();
        assert!(
            global.is_empty(),
            "expected empty global result for `{terms}`"
        );
    }
}
