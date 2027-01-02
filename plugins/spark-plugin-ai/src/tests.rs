use super::model::*;
use super::presets::{OPEN_GEMINI_ACTION_ID, QUICK_AI_ACTION_ID, QuickAiPayload};
use super::query::*;

use std::cell::RefCell;
use std::collections::BTreeMap;

pub(super) struct MemHost {
    pub(super) canceled: bool,
    kv: RefCell<BTreeMap<String, String>>,
    pub(super) fail_set: Option<String>,
}

impl MemHost {
    pub(super) fn new() -> Self {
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

pub(super) fn request(trigger: Option<&str>, terms: &str) -> QueryRequest {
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

pub(super) fn parse_quick_payload(action: &Action) -> QuickAiPayload {
    assert_eq!(action.kind, ActionKind::PluginExecute);
    assert_eq!(action.id, QUICK_AI_ACTION_ID);
    QuickAiPayload::from_json(&action.target).expect("valid QuickAiPayload JSON")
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
fn empty_gpt_surfaces_five_quick_presets_then_web_models() {
    let host = MemHost::new();
    let items = handle_query(&request(Some("gpt"), ""), &host).expect("query");
    let ids: Vec<&str> = items.iter().map(|item| item.id.as_str()).collect();
    assert_eq!(
        &ids[..5],
        &[
            "ai:quick:fix",
            "ai:quick:summarize",
            "ai:quick:explain",
            "ai:quick:translate",
            "ai:quick:concise",
        ]
    );
    assert_eq!(items[0].autocomplete.as_deref(), Some("gpt fix "));
    assert_eq!(items[0].badge.as_deref(), Some("Quick AI"));
    let payload = parse_quick_payload(&items[0].primary_action);
    assert_eq!(payload.command.as_deref(), Some("fix"));
    assert!(payload.use_context);
    assert!(payload.prompt.is_empty());

    assert_eq!(
        &ids[5..],
        &[
            "ai:gpt-5",
            "ai:gpt-4o",
            "ai:o3",
            "ai:grok-4.7",
            "ai:claude-sonnet",
            "ai:gemini-2.5-pro",
            "ai:perplexity",
        ]
    );
    assert_eq!(items[5].autocomplete.as_deref(), Some("gpt @gpt-5 "));
    assert_eq!(items[5].badge.as_deref(), Some("Default"));
    assert_eq!(
        items[5].primary_action.target,
        "https://chatgpt.com/?model=gpt-5"
    );
}

#[test]
fn all_five_preset_commands_emit_quick_ai_payloads_and_browser_fallbacks() {
    let host = MemHost::new();
    let cases = [
        ("fix", "Fix Grammar", "teh quick fox"),
        ("summarize", "Summarize", "long meeting notes"),
        ("explain", "Explain Code", "fn main() {}"),
        ("translate", "Translate", "你好世界"),
        (
            "concise",
            "Make Concise",
            "in order to due to the fact that",
        ),
    ];

    for (cmd, expected_title, sample_input) in cases {
        let bare = handle_query(&request(Some("gpt"), cmd), &host).expect("bare preset");
        assert_eq!(bare[0].id, format!("ai:quick:{cmd}"));
        assert_eq!(bare[0].title, format!("Quick AI · {expected_title}"));
        assert_eq!(
            bare[0].autocomplete.as_deref(),
            Some(format!("gpt {cmd} ").as_str())
        );
        let bare_payload = parse_quick_payload(&bare[0].primary_action);
        assert_eq!(bare_payload.command.as_deref(), Some(cmd));
        assert!(bare_payload.use_context);

        let with_arg = handle_query(
            &request(Some("gpt"), &format!("{cmd} {sample_input}")),
            &host,
        )
        .expect("preset with arg");
        assert_eq!(with_arg[0].score, 10_500);
        assert_eq!(
            with_arg[0].title,
            format!("Quick AI · {expected_title}: {sample_input}")
        );
        let payload = parse_quick_payload(&with_arg[0].primary_action);
        assert_eq!(payload.command.as_deref(), Some(cmd));
        assert_eq!(payload.prompt, sample_input);
        assert!(payload.effective_prompt.contains(sample_input));
        assert!(!payload.system_prompt.is_empty());

        let sec_labels: Vec<&str> = with_arg[0]
            .secondary_actions
            .iter()
            .map(|act| act.label.as_str())
            .collect();
        assert_eq!(
            sec_labels,
            vec![
                "Open in ChatGPT",
                "Open in Claude",
                "Open in Perplexity",
                "Open in Gemini",
                "Copy Prompt",
            ]
        );
        let encoded_effective = crate::items::encode_query_component(&payload.effective_prompt);
        assert_eq!(
            with_arg[0].secondary_actions[0].target,
            format!("https://chatgpt.com/?q={encoded_effective}&model=gpt-5")
        );
        assert_eq!(
            with_arg[0].secondary_actions[1].target,
            format!("https://claude.ai/new?q={encoded_effective}")
        );
        assert_eq!(
            with_arg[0].secondary_actions[2].target,
            format!("https://www.perplexity.ai/search?q={encoded_effective}")
        );
        assert_eq!(with_arg[0].secondary_actions[3].id, OPEN_GEMINI_ACTION_ID);
        assert_eq!(
            with_arg[0].secondary_actions[3].kind,
            ActionKind::PluginExecute
        );
        assert_eq!(
            with_arg[0].secondary_actions[3].target,
            payload.effective_prompt
        );
        assert_eq!(with_arg[0].secondary_actions[4].kind, ActionKind::CopyText);
        assert_eq!(
            with_arg[0].secondary_actions[4].target,
            payload.effective_prompt
        );
    }

    let claude_fix =
        handle_query(&request(Some("claude"), "fix teh grammar"), &host).expect("claude fix");
    let claude_fix_payload = parse_quick_payload(&claude_fix[0].primary_action);
    assert_eq!(
        claude_fix_payload.model_hint.as_deref(),
        Some("claude-sonnet")
    );
}

#[test]
fn freeform_prompt_places_quick_ai_first_and_keeps_web_models() {
    let host = MemHost::new();
    let items =
        handle_query(&request(Some("gpt"), "how do rust lifetimes work"), &host).expect("freeform");
    assert_eq!(items[0].id, "ai:quick:ask");
    assert_eq!(items[0].title, "Quick AI: how do rust lifetimes work");
    let payload = parse_quick_payload(&items[0].primary_action);
    assert!(payload.command.is_none());
    assert_eq!(payload.prompt, "how do rust lifetimes work");
    assert!(!payload.use_context);

    assert_eq!(items[1].id, "ai:gpt-5");
    assert_eq!(
        items[1].primary_action.target,
        "https://chatgpt.com/?q=how%20do%20rust%20lifetimes%20work&model=gpt-5"
    );
    assert_eq!(items[1].secondary_actions[0].id, QUICK_AI_ACTION_ID);
    assert!(items.iter().any(|item| item.id == "ai:claude-sonnet"));
    assert!(items.iter().any(|item| item.id == "ai:gemini-2.5-pro"));
    assert!(items.iter().any(|item| item.id == "ai:perplexity"));
}

#[test]
fn gemini_prompt_action_copies_prompt_and_opens_gemini_cleanly() {
    let host = MemHost::new();
    let gemini = handle_query(
        &request(Some("gemini"), "draw an architecture diagram"),
        &host,
    )
    .expect("gemini");
    assert_eq!(gemini[0].id, "ai:gemini-2.5-pro");
    assert_eq!(gemini[0].primary_action.id, OPEN_GEMINI_ACTION_ID);
    assert_eq!(gemini[0].primary_action.kind, ActionKind::PluginExecute);
    assert_eq!(
        gemini[0].primary_action.target,
        "draw an architecture diagram"
    );

    let outcome = handle_execute(
        OPEN_GEMINI_ACTION_ID,
        &gemini[0].primary_action.target,
        &host,
    )
    .expect("execute open_gemini");
    assert!(outcome.close_launcher);
    assert_eq!(
        outcome.copy_text.as_deref(),
        Some("draw an architecture diagram")
    );
    assert_eq!(
        outcome.open_url.as_deref(),
        Some("https://gemini.google.com/app")
    );
    assert_eq!(
        outcome.toast.as_deref(),
        Some("Prompt copied — paste into Gemini")
    );

    let browse = handle_query(&request(Some("gemini"), ""), &host).expect("empty gemini");
    assert_eq!(browse[0].primary_action.kind, ActionKind::OpenUrl);
    assert_eq!(
        browse[0].primary_action.target,
        "https://gemini.google.com/app"
    );
}
