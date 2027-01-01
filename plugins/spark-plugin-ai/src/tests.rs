use super::model::*;
use super::query::*;

use std::cell::RefCell;
use std::collections::BTreeMap;

struct MemHost {
    canceled: bool,
    kv: RefCell<BTreeMap<String, String>>,
    fail_set: Option<String>,
}

impl MemHost {
    fn new() -> Self {
        Self {
            canceled: false,
            kv: RefCell::new(BTreeMap::new()),
            fail_set: None,
        }
    }
}

impl PluginHost for MemHost {
    fn is_canceled(&self) -> bool {
        self.canceled
    }

    fn kv_get(&self, key: &str) -> Option<String> {
        self.kv.borrow().get(key).cloned()
    }

    fn kv_set(&self, key: &str, value: &str) -> Result<(), String> {
        if let Some(message) = &self.fail_set {
            return Err(message.clone());
        }
        self.kv
            .borrow_mut()
            .insert(key.to_string(), value.to_string());
        Ok(())
    }
}

fn request(trigger: Option<&str>, terms: &str) -> QueryRequest {
    let raw_query = match trigger {
        Some(trigger) if terms.is_empty() => trigger.to_string(),
        Some(trigger) => format!("{trigger} {terms}"),
        None => terms.to_string(),
    };
    QueryRequest {
        raw_query,
        trigger: trigger.map(str::to_string),
        terms: terms.to_string(),
        limit: 20,
    }
}

fn titles(items: &[Item]) -> Vec<&str> {
    items.iter().map(|item| item.title.as_str()).collect()
}

#[test]
fn metadata_matches_manifest() {
    let manifest = include_str!("../spark-plugin.toml");
    let meta = plugin_metadata();
    assert!(manifest.contains(&format!("id = \"{}\"", meta.id)));
    assert!(manifest.contains(&format!("name = \"{}\"", meta.name)));
    assert!(manifest.contains(&format!("version = \"{}\"", meta.version)));
    assert!(manifest.contains(&format!("description = \"{}\"", meta.description)));
    assert!(manifest.contains(&format!("trigger = \"{}\"", meta.default_trigger)));
    assert!(manifest.contains(&format!("icon_key = \"{}\"", meta.icon_key)));
    assert!(manifest.contains(&format!("accent_hex = \"{}\"", meta.accent_hex)));
    assert!(manifest.contains(&format!("placeholder = \"{}\"", meta.placeholder)));
}

#[test]
fn empty_gpt_browses_models_with_tab_autocomplete() {
    let host = MemHost::new();
    let items = handle_query(&request(Some("gpt"), ""), &host).expect("query");
    assert_eq!(
        titles(&items),
        vec![
            "ChatGPT · GPT-5",
            "ChatGPT · GPT-4o",
            "ChatGPT · o3",
            "Grok 4.7",
            "Claude Sonnet",
            "Gemini 2.5 Pro",
            "Perplexity",
        ]
    );
    assert_eq!(items[0].autocomplete.as_deref(), Some("gpt @gpt-5 "));
    assert_eq!(items[2].autocomplete.as_deref(), Some("gpt @o3 "));
    assert_eq!(items[3].autocomplete.as_deref(), Some("gpt @grok "));
    assert_eq!(items[4].autocomplete.as_deref(), Some("gpt @claude "));
    assert_eq!(items[5].autocomplete.as_deref(), Some("gpt @gemini "));
    assert_eq!(items[6].autocomplete.as_deref(), Some("gpt @perplexity "));
    assert_eq!(
        items[0].primary_action.target,
        "https://chatgpt.com/?model=gpt-5"
    );
    assert_eq!(items[0].badge.as_deref(), Some("Default"));
    assert_eq!(items[0].primary_action.kind, ActionKind::OpenUrl);
    assert_eq!(items[0].secondary_actions[0].id, "set_default_model");
    assert_eq!(
        items[0].secondary_actions[0].kind,
        ActionKind::PluginExecute
    );
    assert_eq!(items[0].secondary_actions[0].target, "gpt-5");
    assert_eq!(items[3].primary_action.target, "https://grok.com/");
    assert_eq!(items[4].primary_action.target, "https://claude.ai/new");
    assert_eq!(
        items[5].primary_action.target,
        "https://gemini.google.com/app"
    );
    assert_eq!(items[6].primary_action.target, "https://www.perplexity.ai/");
}

#[test]
fn prompt_ranks_default_model_then_alternates() {
    let host = MemHost::new();
    let items =
        handle_query(&request(Some("gpt"), "explain rust lifetimes"), &host).expect("query");
    assert_eq!(
        items[0].title,
        "New ChatGPT (GPT-5) session: explain rust lifetimes"
    );
    assert_eq!(
        titles(&items)[..6],
        [
            "New ChatGPT (GPT-5) session: explain rust lifetimes",
            "New ChatGPT (o3) session: explain rust lifetimes",
            "New ChatGPT (GPT-4o) session: explain rust lifetimes",
            "New Grok (4.7) session: explain rust lifetimes",
            "New Claude (Sonnet) session: explain rust lifetimes",
            "New Perplexity session: explain rust lifetimes",
        ]
    );
    assert_eq!(
        items[0].primary_action.target,
        "https://chatgpt.com/?q=explain%20rust%20lifetimes&model=gpt-5"
    );
    assert!(items[0].autocomplete.is_none());
    assert_eq!(
        items[0].preview_text.as_deref(),
        Some("explain rust lifetimes")
    );
    assert!(items.iter().any(|item| item.id == "ai:gemini-2.5-pro"));
    assert!(items.iter().any(|item| item.id == "ai:o4-mini"));
    assert!(items.iter().any(|item| item.id == "ai:claude-opus"));
}

#[test]
fn at_model_pins_exact_match_with_top_score() {
    let host = MemHost::new();
    let items =
        handle_query(&request(Some("gpt"), "@o3 explain rust lifetimes"), &host).expect("query");
    assert_eq!(items[0].score, 10_000);
    assert_eq!(items[0].id, "ai:o3");
    assert_eq!(
        items[0].title,
        "New ChatGPT (o3) session: explain rust lifetimes"
    );
    assert_eq!(
        items[0].primary_action.target,
        "https://chatgpt.com/?q=explain%20rust%20lifetimes&model=o3"
    );
    let ids: Vec<&str> = items.iter().map(|item| item.id.as_str()).collect();
    assert_eq!(ids, vec!["ai:o3"]);
}

#[test]
fn at_grok_and_at_claude_open_provider_urls() {
    let host = MemHost::new();
    let grok = handle_query(
        &request(Some("gpt"), "@grok compare wasmi vs wasmtime"),
        &host,
    )
    .expect("grok");
    assert_eq!(grok[0].score, 10_000);
    assert_eq!(grok[0].id, "ai:grok-4.7");
    assert_eq!(
        grok[0].primary_action.target,
        "https://grok.com/?q=compare%20wasmi%20vs%20wasmtime"
    );
    assert_eq!(grok[1].id, "ai:grok-4.6");

    let claude = handle_query(
        &request(Some("GPT"), "@claude compare wasmi vs wasmtime"),
        &host,
    )
    .expect("claude");
    assert_eq!(claude[0].score, 10_000);
    assert_eq!(claude[0].id, "ai:claude-sonnet");
    assert_eq!(
        claude[0].title,
        "New Claude (Sonnet) session: compare wasmi vs wasmtime"
    );
    assert_eq!(
        claude[0].primary_action.target,
        "https://claude.ai/new?q=compare%20wasmi%20vs%20wasmtime"
    );
}

#[test]
fn provider_triggers_and_leading_subcommands_scope_results() {
    let host = MemHost::new();
    let claude = handle_query(&request(Some("claude"), "ship the plugin"), &host).expect("claude");
    assert_eq!(claude[0].id, "ai:claude-sonnet");
    assert_eq!(claude[1].id, "ai:claude-opus");
    assert_eq!(claude.len(), 2);

    let grok = handle_query(&request(None, "grok trace the host"), &host).expect("grok");
    assert_eq!(grok[0].id, "ai:grok-4.7");
    assert_eq!(
        grok[0].primary_action.target,
        "https://grok.com/?q=trace%20the%20host"
    );

    let gemini = handle_query(&request(Some("gemini"), "draw a diagram"), &host).expect("gemini");
    assert_eq!(gemini[0].id, "ai:gemini-2.5-pro");
    assert_eq!(
        gemini[0].primary_action.target,
        "https://gemini.google.com/app"
    );
    assert_eq!(gemini[0].secondary_actions[0].kind, ActionKind::CopyText);
    assert_eq!(gemini[0].secondary_actions[0].label, "Copy Prompt");
    assert_eq!(gemini[0].secondary_actions[0].target, "draw a diagram");
    assert_eq!(gemini[0].secondary_actions[1].id, "set_default_model");
    assert_eq!(gemini[0].secondary_actions[1].target, "gemini-2.5-pro");

    let pplx = handle_query(&request(Some("pplx"), "wit bindgen"), &host).expect("pplx");
    assert_eq!(pplx[0].id, "ai:perplexity");
    assert_eq!(
        pplx[0].primary_action.target,
        "https://www.perplexity.ai/search?q=wit%20bindgen"
    );

    let ai = handle_query(&request(Some("ai"), ""), &host).expect("ai");
    assert_eq!(ai[0].autocomplete.as_deref(), Some("ai @gpt-5 "));
    assert_eq!(ai[0].id, "ai:gpt-5");
}

#[test]
fn set_default_model_persists_and_sorts_first() {
    let host = MemHost::new();
    let outcome = handle_execute("set_default_model", "o3", &host).expect("execute");
    assert!(!outcome.close_launcher);
    assert_eq!(
        outcome.toast.as_deref(),
        Some("Default AI model set to ChatGPT · o3")
    );
    assert_eq!(host.kv_get(DEFAULT_MODEL_KEY).as_deref(), Some("o3"));

    let prompted = handle_query(&request(Some("gpt"), "lifetimes"), &host).expect("prompt");
    assert_eq!(prompted[0].id, "ai:o3");
    assert_eq!(prompted[0].title, "New ChatGPT (o3) session: lifetimes");
    assert_eq!(prompted[0].badge.as_deref(), Some("Default"));
    assert_eq!(
        prompted[0].primary_action.target,
        "https://chatgpt.com/?q=lifetimes&model=o3"
    );
    assert!(prompted.iter().any(|item| item.id == "ai:gpt-5"));

    let browse = handle_query(&request(Some("gpt"), ""), &host).expect("browse");
    assert_eq!(browse[0].id, "ai:o3");
    assert_eq!(browse[0].autocomplete.as_deref(), Some("gpt @o3 "));
    assert_eq!(
        browse[0].primary_action.target,
        "https://chatgpt.com/?model=o3"
    );
    assert_eq!(
        titles(&browse),
        vec![
            "ChatGPT · o3",
            "ChatGPT · GPT-5",
            "ChatGPT · GPT-4o",
            "Grok 4.7",
            "Claude Sonnet",
            "Gemini 2.5 Pro",
            "Perplexity",
        ]
    );
}

#[test]
fn provider_scope_keeps_foreign_default_from_taking_over() {
    let host = MemHost::new();
    handle_execute("set_default_model", "grok", &host).expect("alias stored canonically");
    assert_eq!(host.kv_get(DEFAULT_MODEL_KEY).as_deref(), Some("grok-4.7"));

    let claude = handle_query(&request(Some("claude"), "review this diff"), &host).expect("claude");
    assert_eq!(claude[0].id, "ai:claude-sonnet");

    let gpt = handle_query(&request(Some("gpt"), "review this diff"), &host).expect("gpt");
    assert_eq!(gpt[0].id, "ai:grok-4.7");
}

#[test]
fn encodes_reserved_characters_and_unicode() {
    let host = MemHost::new();
    let items = handle_query(&request(Some("gpt"), "@gpt-4o a b&c=d 你好"), &host).expect("query");
    assert_eq!(items[0].score, 10_000);
    assert_eq!(
        items[0].primary_action.target,
        "https://chatgpt.com/?q=a%20b%26c%3Dd%20%E4%BD%A0%E5%A5%BD&model=gpt-4o"
    );
}

#[test]
fn partial_model_prefix_narrows_without_dropping_siblings() {
    let host = MemHost::new();
    let items = handle_query(&request(Some("gpt"), "@o"), &host).expect("query");
    let ids: Vec<&str> = items.iter().map(|item| item.id.as_str()).collect();
    assert!(ids.contains(&"ai:o3"));
    assert!(ids.contains(&"ai:o4-mini"));
    assert!(ids.contains(&"ai:claude-opus"));
    assert!(!ids.contains(&"ai:gpt-5"));
    assert_eq!(items[0].autocomplete.as_deref(), Some("gpt @o3 "));
}

#[test]
fn unknown_model_token_falls_back_to_prompt() {
    let host = MemHost::new();
    let items = handle_query(&request(Some("gpt"), "@not-a-model hello"), &host).expect("query");
    assert_eq!(items[0].id, "ai:gpt-5");
    assert_eq!(
        items[0].title,
        "New ChatGPT (GPT-5) session: @not-a-model hello"
    );
}

#[test]
fn limit_truncates_ranked_items() {
    let host = MemHost::new();
    let mut input = request(Some("gpt"), "hello");
    input.limit = 2;
    let items = handle_query(&input, &host).expect("query");
    assert_eq!(items.len(), 2);
    assert_eq!(items[0].id, "ai:gpt-5");
    assert_eq!(items[1].id, "ai:o3");
}

#[test]
fn cancellation_skips_results_and_writes() {
    let mut host = MemHost::new();
    host.canceled = true;
    let items = handle_query(&request(Some("gpt"), "hello"), &host).expect("query");
    assert!(items.is_empty());
    let outcome = handle_execute("set_default_model", "o3", &host).expect("execute");
    assert_eq!(outcome, Outcome::default());
    assert!(host.kv_get(DEFAULT_MODEL_KEY).is_none());
}

#[test]
fn execute_rejects_unknown_actions_and_models() {
    let host = MemHost::new();
    let action = handle_execute("launch", "gpt-5", &host).expect_err("action");
    assert!(action.contains("unknown action"));
    let model = handle_execute("set_default_model", "gpt-9", &host).expect_err("model");
    assert!(model.contains("unknown model"));
    assert!(host.kv_get(DEFAULT_MODEL_KEY).is_none());
}

#[test]
fn execute_surfaces_kv_errors() {
    let mut host = MemHost::new();
    host.fail_set = Some("disk full".to_string());
    let error = handle_execute("set_default_model", "o3", &host).expect_err("kv");
    assert_eq!(error, "disk full");
}

#[test]
fn empty_o4_mini_selection_uses_model_only_chatgpt_url() {
    let host = MemHost::new();
    let items = handle_query(&request(Some("gpt"), "@o4-mini"), &host).expect("query");
    assert_eq!(items[0].score, 10_000);
    assert_eq!(
        items[0].primary_action.target,
        "https://chatgpt.com/?model=o4-mini"
    );
    assert_eq!(items[0].autocomplete.as_deref(), Some("gpt @o4-mini "));
}
