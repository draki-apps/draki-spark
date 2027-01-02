use super::model::*;
use super::presets::{PresetCommand, QUICK_AI_ACTION_ID, QuickAiPayload};
use super::query::*;
use super::tests::{MemHost, parse_quick_payload, request};

fn item_ids(items: &[Item]) -> Vec<&str> {
    items.iter().map(|item| item.id.as_str()).collect()
}

#[test]
fn at_model_and_provider_triggers_scope_and_encode_urls() {
    let host = MemHost::new();

    let o3 = handle_query(&request(Some("gpt"), "@o3 a b&c=d 你好"), &host).expect("o3");
    assert_eq!(item_ids(&o3), vec!["ai:o3"]);
    assert_eq!(o3[0].score, 10_000);
    assert_eq!(
        o3[0].primary_action.target,
        "https://chatgpt.com/?q=a%20b%26c%3Dd%20%E4%BD%A0%E5%A5%BD&model=o3"
    );

    let claude = handle_query(&request(Some("claude"), "ship the plugin"), &host).expect("claude");
    assert_eq!(
        item_ids(&claude),
        vec!["ai:claude-sonnet", "ai:claude-opus"]
    );
    assert_eq!(
        claude[0].primary_action.target,
        "https://claude.ai/new?q=ship%20the%20plugin"
    );

    for (trig, terms, expected_prompt, expected_url) in [
        (
            None,
            "grok trace the host",
            "trace the host",
            "https://grok.com/?q=trace%20the%20host",
        ),
        (
            Some("grok"),
            "summarize diff",
            "summarize diff",
            "https://grok.com/?q=summarize%20diff",
        ),
        (
            Some("grok"),
            "summarize",
            "summarize",
            "https://grok.com/?q=summarize",
        ),
        (
            Some("grok"),
            "@not-a-model summarize diff",
            "@not-a-model summarize diff",
            "https://grok.com/?q=%40not-a-model%20summarize%20diff",
        ),
    ] {
        let items = handle_query(&request(trig, terms), &host).expect("grok");
        assert_eq!(item_ids(&items), vec!["ai:grok-4.7", "ai:grok-4.6"]);
        assert_eq!(items[0].primary_action.target, expected_url);
        let sec = parse_quick_payload(&items[0].secondary_actions[0]);
        assert!(sec.command.is_none());
        assert_eq!(sec.prompt, expected_prompt);
    }

    let grok_empty = handle_query(&request(Some("grok"), ""), &host).expect("empty grok");
    assert_eq!(item_ids(&grok_empty), vec!["ai:grok-4.7", "ai:grok-4.6"]);
    assert_eq!(grok_empty[0].primary_action.target, "https://grok.com/");

    for (terms, expected_url) in [
        (
            "explain wit bindgen",
            "https://www.perplexity.ai/search?q=explain%20wit%20bindgen",
        ),
        ("", "https://www.perplexity.ai/"),
    ] {
        let pplx = handle_query(&request(Some("pplx"), terms), &host).expect("pplx");
        assert_eq!(item_ids(&pplx), vec!["ai:perplexity"]);
        assert_eq!(pplx[0].primary_action.target, expected_url);
    }
}

#[test]
fn set_default_model_persists_and_updates_web_fallbacks() {
    let host = MemHost::new();
    let outcome = handle_execute("set_default_model", "o3", &host).expect("execute");
    assert!(!outcome.close_launcher);
    assert_eq!(host.kv_get(DEFAULT_MODEL_KEY).as_deref(), Some("o3"));

    let prompted = handle_query(&request(Some("gpt"), "check lifetimes"), &host).expect("prompt");
    assert_eq!(prompted[0].id, "ai:quick:ask");
    assert_eq!(
        prompted[0].secondary_actions[0].target,
        "https://chatgpt.com/?q=check%20lifetimes&model=o3"
    );
    assert_eq!(prompted[1].id, "ai:o3");
    assert_eq!(prompted[1].badge.as_deref(), Some("Default"));
}

#[test]
fn model_prefix_unknown_fallback_limit_cancellation_and_errors() {
    let host = MemHost::new();
    let partial = handle_query(&request(Some("gpt"), "@o"), &host).expect("prefix");
    let ids = item_ids(&partial);
    assert!(ids.contains(&"ai:o3"));
    assert!(ids.contains(&"ai:o4-mini"));
    assert!(!ids.contains(&"ai:gpt-5"));

    let unknown = handle_query(&request(Some("gpt"), "@not-a-model hi"), &host).expect("unknown");
    assert_eq!(unknown[0].id, "ai:quick:ask");
    assert_eq!(unknown[1].id, "ai:gpt-5");

    let mut limited = request(Some("gpt"), "hello");
    limited.limit = 2;
    let truncated = handle_query(&limited, &host).expect("limit");
    assert_eq!(truncated.len(), 2);

    let valid_quick = QuickAiPayload::for_prompt("ping", None).to_json();
    let quick_out = handle_execute(QUICK_AI_ACTION_ID, &valid_quick, &host).expect("quick_ai");
    assert_eq!(quick_out.toast.as_deref(), Some("Quick AI"));
    let preset_quick = QuickAiPayload::for_preset(PresetCommand::Fix, "teh typo", None).to_json();
    let preset_out =
        handle_execute(QUICK_AI_ACTION_ID, &preset_quick, &host).expect("preset quick_ai");
    assert_eq!(preset_out.toast.as_deref(), Some("Quick AI: Fix Grammar"));

    let bad_json_err =
        handle_execute(QUICK_AI_ACTION_ID, "{bad-json", &host).expect_err("bad payload");
    assert!(bad_json_err.starts_with("invalid Quick AI payload:"));
    assert_eq!(
        handle_execute("launch", "gpt-5", &host).expect_err("unknown action"),
        "unknown action `launch`"
    );
    assert_eq!(
        handle_execute("set_default_model", "gpt-9", &host).expect_err("unknown model"),
        "unknown model `gpt-9`"
    );

    let mut canceled_host = MemHost::new();
    canceled_host.canceled = true;
    assert!(
        handle_query(&request(Some("gpt"), "hello"), &canceled_host)
            .expect("canceled")
            .is_empty()
    );
    assert_eq!(
        handle_execute("set_default_model", "o3", &canceled_host).expect("canceled exec"),
        Outcome::default()
    );

    let mut failing_host = MemHost::new();
    failing_host.fail_set = Some("disk full".to_string());
    assert_eq!(
        handle_execute("set_default_model", "o3", &failing_host).expect_err("kv err"),
        "disk full"
    );
}
