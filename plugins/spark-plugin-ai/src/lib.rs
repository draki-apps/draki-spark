//! Data-only AI session launcher for ChatGPT, Grok, Claude, Gemini, and Perplexity.
//!
//! Ranking, model selection, and URL building are pure Rust so they can be tested on the host.
//! WIT bindings are compiled only for `wasm32-wasip2`.

#![cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]

const DEFAULT_MODEL_KEY: &str = "default_model";
const DEFAULT_KEYWORD: &str = "gpt";
const BUILTIN_DEFAULT_MODEL: &str = "gpt-5";

const TRIGGERS: &[&str] = &["gpt", "ai", "claude", "grok", "gemini", "pplx"];

const BROWSE_IDS: &[&str] = &[
    "gpt-5",
    "gpt-4o",
    "o3",
    "grok-4.7",
    "claude-sonnet",
    "gemini-2.5-pro",
    "perplexity",
];

const PROMPT_IDS: &[&str] = &[
    "gpt-5",
    "o3",
    "gpt-4o",
    "grok-4.7",
    "claude-sonnet",
    "perplexity",
    "gemini-2.5-pro",
    "o4-mini",
    "grok-4.6",
    "claude-opus",
    "gemini-2.5-flash",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Provider {
    ChatGpt,
    Grok,
    Claude,
    Gemini,
    Perplexity,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Model {
    index: u16,
    id: &'static str,
    provider: Provider,
    aliases: &'static [&'static str],
    browse_title: &'static str,
    session_prefix: &'static str,
    autocomplete_token: &'static str,
}

const MODELS: [Model; 11] = [
    Model {
        index: 0,
        id: "gpt-5",
        provider: Provider::ChatGpt,
        aliases: &["gpt-5", "gpt5", "gpt", "chatgpt"],
        browse_title: "ChatGPT · GPT-5",
        session_prefix: "New ChatGPT (GPT-5) session",
        autocomplete_token: "@gpt-5",
    },
    Model {
        index: 1,
        id: "gpt-4o",
        provider: Provider::ChatGpt,
        aliases: &["gpt-4o", "gpt4o", "4o"],
        browse_title: "ChatGPT · GPT-4o",
        session_prefix: "New ChatGPT (GPT-4o) session",
        autocomplete_token: "@gpt-4o",
    },
    Model {
        index: 2,
        id: "o3",
        provider: Provider::ChatGpt,
        aliases: &["o3"],
        browse_title: "ChatGPT · o3",
        session_prefix: "New ChatGPT (o3) session",
        autocomplete_token: "@o3",
    },
    Model {
        index: 3,
        id: "o4-mini",
        provider: Provider::ChatGpt,
        aliases: &["o4-mini", "o4mini", "o4"],
        browse_title: "ChatGPT · o4-mini",
        session_prefix: "New ChatGPT (o4-mini) session",
        autocomplete_token: "@o4-mini",
    },
    Model {
        index: 4,
        id: "grok-4.7",
        provider: Provider::Grok,
        aliases: &["grok-4.7", "grok-4-7", "grok4.7", "grok"],
        browse_title: "Grok 4.7",
        session_prefix: "New Grok (4.7) session",
        autocomplete_token: "@grok",
    },
    Model {
        index: 5,
        id: "grok-4.6",
        provider: Provider::Grok,
        aliases: &["grok-4.6", "grok-4-6", "grok4.6"],
        browse_title: "Grok 4.6",
        session_prefix: "New Grok (4.6) session",
        autocomplete_token: "@grok-4.6",
    },
    Model {
        index: 6,
        id: "claude-sonnet",
        provider: Provider::Claude,
        aliases: &["claude-sonnet", "sonnet", "claude"],
        browse_title: "Claude Sonnet",
        session_prefix: "New Claude (Sonnet) session",
        autocomplete_token: "@claude",
    },
    Model {
        index: 7,
        id: "claude-opus",
        provider: Provider::Claude,
        aliases: &["claude-opus", "opus"],
        browse_title: "Claude Opus",
        session_prefix: "New Claude (Opus) session",
        autocomplete_token: "@opus",
    },
    Model {
        index: 8,
        id: "gemini-2.5-pro",
        provider: Provider::Gemini,
        aliases: &["gemini-2.5-pro", "gemini-pro", "gemini"],
        browse_title: "Gemini 2.5 Pro",
        session_prefix: "New Gemini (2.5 Pro) session",
        autocomplete_token: "@gemini",
    },
    Model {
        index: 9,
        id: "gemini-2.5-flash",
        provider: Provider::Gemini,
        aliases: &["gemini-2.5-flash", "gemini-flash", "flash"],
        browse_title: "Gemini 2.5 Flash",
        session_prefix: "New Gemini (2.5 Flash) session",
        autocomplete_token: "@flash",
    },
    Model {
        index: 10,
        id: "perplexity",
        provider: Provider::Perplexity,
        aliases: &["perplexity", "pplx"],
        browse_title: "Perplexity",
        session_prefix: "New Perplexity session",
        autocomplete_token: "@perplexity",
    },
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ActionKind {
    OpenUrl,
    CopyText,
    PluginExecute,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Action {
    id: String,
    label: String,
    shortcut_hint: String,
    kind: ActionKind,
    target: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Item {
    id: String,
    title: String,
    subtitle: String,
    icon_key: String,
    badge: Option<String>,
    path: Option<String>,
    preview_text: Option<String>,
    autocomplete: Option<String>,
    score: i64,
    primary_action: Action,
    secondary_actions: Vec<Action>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct QueryRequest {
    raw_query: String,
    trigger: Option<String>,
    terms: String,
    limit: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Outcome {
    close_launcher: bool,
    toast: Option<String>,
    copy_text: Option<String>,
    open_url: Option<String>,
    replace_query: Option<String>,
}

struct PluginMetadata {
    id: &'static str,
    name: &'static str,
    version: &'static str,
    description: &'static str,
    default_trigger: &'static str,
    icon_key: &'static str,
    accent_hex: &'static str,
    placeholder: &'static str,
}

struct ParsedQuery {
    keyword: String,
    scope: Option<Provider>,
    model_filter: Option<String>,
    prompt: String,
    body: String,
}

trait PluginHost {
    fn is_canceled(&self) -> bool;
    fn kv_get(&self, key: &str) -> Option<String>;
    fn kv_set(&self, key: &str, value: &str) -> Result<(), String>;
}

fn plugin_metadata() -> PluginMetadata {
    PluginMetadata {
        id: "ai",
        name: "AI Chat & Models",
        version: env!("CARGO_PKG_VERSION"),
        description: "Start new AI chat sessions in ChatGPT, Grok, Claude, Gemini, or Perplexity with model selection",
        default_trigger: "gpt",
        icon_key: "sparkle",
        accent_hex: "#10A37F",
        placeholder: "Ask GPT or type @model <prompt> (e.g. @o3, @grok, @claude)...",
    }
}

fn handle_query(input: &QueryRequest, host: &dyn PluginHost) -> Result<Vec<Item>, String> {
    if host.is_canceled() {
        return Ok(Vec::new());
    }

    let mut parsed = parse_query(input);
    let saved = saved_default(host);
    if host.is_canceled() {
        return Ok(Vec::new());
    }

    let mut models = select_models(&parsed, saved);
    if models.is_empty() && parsed.model_filter.is_some() {
        parsed.prompt = parsed.body.clone();
        parsed.model_filter = None;
        models = select_models(&parsed, saved);
    }

    let top_explicit = explicit_top_match(&parsed, &models);
    let mut items = Vec::with_capacity(models.len());
    for (index, model) in models.iter().enumerate() {
        items.push(make_item(model, &parsed, saved, index, top_explicit));
    }

    let limit = input.limit as usize;
    if items.len() > limit {
        items.truncate(limit);
    }
    Ok(items)
}

fn handle_execute(
    action_id: &str,
    payload: &str,
    host: &dyn PluginHost,
) -> Result<Outcome, String> {
    if host.is_canceled() {
        return Ok(Outcome::default());
    }
    if action_id != "set_default_model" {
        return Err(format!("unknown action `{action_id}`"));
    }
    let model = resolve_model(payload).ok_or_else(|| format!("unknown model `{payload}`"))?;
    host.kv_set(DEFAULT_MODEL_KEY, model.id)?;
    Ok(Outcome {
        close_launcher: false,
        toast: Some(format!("Default AI model set to {}", model.browse_title)),
        copy_text: None,
        open_url: None,
        replace_query: None,
    })
}

fn parse_query(input: &QueryRequest) -> ParsedQuery {
    let (keyword, body) = resolve_keyword_and_body(input);
    let body = body.trim().to_string();
    let (model_filter, prompt) = split_model_filter(&body);
    ParsedQuery {
        scope: scope_for(&keyword),
        keyword,
        model_filter,
        prompt,
        body,
    }
}

fn resolve_keyword_and_body(input: &QueryRequest) -> (String, String) {
    if let Some(trigger) = input.trigger.as_deref() {
        let keyword = trigger.trim().to_ascii_lowercase();
        if is_ai_trigger(&keyword) {
            return (keyword, input.terms.clone());
        }
    }
    if let Some(split) = split_leading_trigger(&input.terms) {
        return split;
    }
    if let Some(split) = split_leading_trigger(&input.raw_query) {
        return split;
    }
    (DEFAULT_KEYWORD.to_string(), input.terms.clone())
}

fn split_leading_trigger(text: &str) -> Option<(String, String)> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    let (first, rest) = match text.split_once(char::is_whitespace) {
        Some((first, rest)) => (first, rest.trim()),
        None => (text, ""),
    };
    let keyword = first.to_ascii_lowercase();
    if is_ai_trigger(&keyword) {
        Some((keyword, rest.to_string()))
    } else {
        None
    }
}

fn split_model_filter(body: &str) -> (Option<String>, String) {
    let Some(after) = body.strip_prefix('@') else {
        return (None, body.to_string());
    };
    let after = after.trim_start();
    if after.is_empty() {
        return (None, String::new());
    }
    let (token, prompt) = match after.split_once(char::is_whitespace) {
        Some((token, prompt)) => (token.trim(), prompt.trim()),
        None => (after.trim(), ""),
    };
    if token.is_empty() {
        return (None, body.to_string());
    }
    (Some(token.to_string()), prompt.to_string())
}

fn is_ai_trigger(keyword: &str) -> bool {
    TRIGGERS.contains(&keyword)
}

fn scope_for(keyword: &str) -> Option<Provider> {
    match keyword {
        "claude" => Some(Provider::Claude),
        "grok" => Some(Provider::Grok),
        "gemini" => Some(Provider::Gemini),
        "pplx" => Some(Provider::Perplexity),
        _ => None,
    }
}

fn saved_default(host: &dyn PluginHost) -> Option<&'static Model> {
    let value = host.kv_get(DEFAULT_MODEL_KEY)?;
    resolve_model(value.trim())
}

fn resolve_model(token: &str) -> Option<&'static Model> {
    let token = token.trim();
    if token.is_empty() {
        return None;
    }
    MODELS.iter().find(|model| {
        model.id.eq_ignore_ascii_case(token)
            || model
                .aliases
                .iter()
                .any(|alias| alias.eq_ignore_ascii_case(token))
    })
}

fn select_models(parsed: &ParsedQuery, saved: Option<&Model>) -> Vec<&'static Model> {
    if let Some(filter) = parsed.model_filter.as_deref() {
        let mut matched: Vec<&Model> = MODELS
            .iter()
            .filter(|model| match_quality(model, filter).is_some())
            .collect();
        matched.sort_by_key(|model| rank(model, filter, saved));
        return matched;
    }

    let preferred = effective_default(parsed.scope, saved);
    let ids: Vec<&str> = if let Some(provider) = parsed.scope {
        MODELS
            .iter()
            .filter(|model| model.provider == provider)
            .map(|model| model.id)
            .collect()
    } else if parsed.prompt.is_empty() {
        BROWSE_IDS.to_vec()
    } else {
        PROMPT_IDS.to_vec()
    };
    order_with_default(&ids, preferred)
}

fn effective_default(scope: Option<Provider>, saved: Option<&Model>) -> Option<&'static Model> {
    match scope {
        None => saved
            .map(|model| model.id)
            .and_then(model_by_id)
            .or_else(|| model_by_id(BUILTIN_DEFAULT_MODEL)),
        Some(provider) => saved
            .filter(|model| model.provider == provider)
            .map(|model| model.id)
            .and_then(model_by_id)
            .or_else(|| MODELS.iter().find(|model| model.provider == provider)),
    }
}

fn order_with_default(ids: &[&str], preferred: Option<&'static Model>) -> Vec<&'static Model> {
    let mut ordered = Vec::with_capacity(ids.len().saturating_add(1));
    if let Some(model) = preferred {
        ordered.push(model);
    }
    for id in ids {
        if preferred.is_some_and(|model| model.id == *id) {
            continue;
        }
        if let Some(model) = model_by_id(id) {
            if ordered.iter().any(|existing| existing.id == model.id) {
                continue;
            }
            ordered.push(model);
        }
    }
    ordered
}

fn model_by_id(id: &str) -> Option<&'static Model> {
    MODELS
        .iter()
        .find(|model| model.id.eq_ignore_ascii_case(id))
}

fn match_quality(model: &Model, filter: &str) -> Option<u8> {
    if filter.is_empty() {
        return None;
    }
    if model.id.eq_ignore_ascii_case(filter)
        || model
            .aliases
            .iter()
            .any(|alias| alias.eq_ignore_ascii_case(filter))
    {
        return Some(0);
    }
    let filter_lower = filter.to_ascii_lowercase();
    let id_lower = model.id.to_ascii_lowercase();
    if id_lower.starts_with(&filter_lower)
        || model
            .aliases
            .iter()
            .any(|alias| alias.to_ascii_lowercase().starts_with(&filter_lower))
    {
        return Some(1);
    }
    None
}

fn rank(model: &Model, filter: &str, saved: Option<&Model>) -> (u8, u8, u16) {
    let quality = match_quality(model, filter).unwrap_or(u8::MAX);
    let default_penalty = if saved.is_some_and(|saved| saved.id == model.id) {
        0
    } else {
        1
    };
    (quality, default_penalty, model.index)
}

fn explicit_top_match(parsed: &ParsedQuery, models: &[&Model]) -> bool {
    let Some(filter) = parsed.model_filter.as_deref() else {
        return false;
    };
    match models {
        [_] => true,
        [first, ..] => model_is_exact(first, filter),
        [] => false,
    }
}

fn model_is_exact(model: &Model, filter: &str) -> bool {
    match_quality(model, filter) == Some(0)
}

fn make_item(
    model: &Model,
    parsed: &ParsedQuery,
    saved: Option<&Model>,
    index: usize,
    top_explicit: bool,
) -> Item {
    let prompt = parsed.prompt.as_str();
    let title = if prompt.is_empty() {
        model.browse_title.to_string()
    } else {
        format!("{}: {prompt}", model.session_prefix)
    };
    let autocomplete = if prompt.is_empty() {
        Some(format!("{} {} ", parsed.keyword, model.autocomplete_token))
    } else {
        None
    };
    let badge = is_global_default(model, saved).then(|| "Default".to_string());
    let preview_text = if prompt.is_empty() {
        None
    } else {
        Some(prompt.to_string())
    };

    Item {
        id: format!("ai:{}", model.id),
        title,
        subtitle: subtitle(model, prompt),
        icon_key: "sparkle".to_string(),
        badge,
        path: None,
        preview_text,
        autocomplete,
        score: item_score(index, top_explicit),
        primary_action: Action {
            id: format!("open-{}", model.id),
            label: "Open Session".to_string(),
            shortcut_hint: String::new(),
            kind: ActionKind::OpenUrl,
            target: session_url(model, prompt),
        },
        secondary_actions: secondary_actions(model, prompt),
    }
}

fn is_global_default(model: &Model, saved: Option<&Model>) -> bool {
    match saved {
        Some(saved) => saved.id == model.id,
        None => model.id == BUILTIN_DEFAULT_MODEL,
    }
}

fn subtitle(model: &Model, prompt: &str) -> String {
    if prompt.is_empty() {
        return format!(
            "Enter opens a new session · Tab inserts {}",
            model.autocomplete_token
        );
    }
    match model.provider {
        Provider::ChatGpt => format!("chatgpt.com · {}", model.id),
        Provider::Grok => format!("grok.com · {}", model.id),
        Provider::Claude => format!("claude.ai/new · {}", model.id),
        Provider::Gemini => "gemini.google.com/app · copy prompt to paste".to_string(),
        Provider::Perplexity => "perplexity.ai/search".to_string(),
    }
}

fn secondary_actions(model: &Model, prompt: &str) -> Vec<Action> {
    let mut actions = Vec::with_capacity(2);
    if model.provider == Provider::Gemini && !prompt.is_empty() {
        actions.push(Action {
            id: "copy_prompt".to_string(),
            label: "Copy Prompt".to_string(),
            shortcut_hint: String::new(),
            kind: ActionKind::CopyText,
            target: prompt.to_string(),
        });
    }
    actions.push(Action {
        id: "set_default_model".to_string(),
        label: "Set as Default AI Model".to_string(),
        shortcut_hint: String::new(),
        kind: ActionKind::PluginExecute,
        target: model.id.to_string(),
    });
    actions
}

fn item_score(index: usize, top_explicit: bool) -> i64 {
    if index == 0 && top_explicit {
        10_000
    } else {
        9_000 - index as i64
    }
}

fn session_url(model: &Model, prompt: &str) -> String {
    let encoded_prompt = encode_query_component(prompt);
    let encoded_model = encode_query_component(model.id);
    match model.provider {
        Provider::ChatGpt if prompt.is_empty() => {
            format!("https://chatgpt.com/?model={encoded_model}")
        }
        Provider::ChatGpt => {
            format!("https://chatgpt.com/?q={encoded_prompt}&model={encoded_model}")
        }
        Provider::Grok if prompt.is_empty() => "https://grok.com/".to_string(),
        Provider::Grok => format!("https://grok.com/?q={encoded_prompt}"),
        Provider::Claude if prompt.is_empty() => "https://claude.ai/new".to_string(),
        Provider::Claude => format!("https://claude.ai/new?q={encoded_prompt}"),
        Provider::Gemini => "https://gemini.google.com/app".to_string(),
        Provider::Perplexity if prompt.is_empty() => "https://www.perplexity.ai/".to_string(),
        Provider::Perplexity => {
            format!("https://www.perplexity.ai/search?q={encoded_prompt}")
        }
    }
}

fn encode_query_component(value: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut encoded = String::with_capacity(value.len());
    for byte in value.as_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                encoded.push(char::from(*byte));
            }
            _ => {
                encoded.push('%');
                encoded.push(char::from(HEX[usize::from(byte >> 4)]));
                encoded.push(char::from(HEX[usize::from(byte & 0x0f)]));
            }
        }
    }
    encoded
}

#[cfg(target_arch = "wasm32")]
mod bindings {
    use super::{
        ActionKind as CoreActionKind, Outcome, PluginHost, QueryRequest, handle_execute,
        handle_query, plugin_metadata,
    };

    wit_bindgen::generate!({
        world: "spark-plugin",
        path: "../../crates/spark-plugin-host/wit",
    });

    use draki::spark_plugin::types::{ActionKind, ItemAction};

    struct Component;

    impl Guest for Component {
        fn info() -> PluginInfo {
            let meta = plugin_metadata();
            PluginInfo {
                id: meta.id.to_string(),
                name: meta.name.to_string(),
                version: meta.version.to_string(),
                description: meta.description.to_string(),
                default_trigger: meta.default_trigger.to_string(),
                icon_key: meta.icon_key.to_string(),
                accent_hex: meta.accent_hex.to_string(),
                placeholder: meta.placeholder.to_string(),
            }
        }

        fn query(input: QueryInput) -> Result<Vec<ResultItem>, String> {
            let request = QueryRequest {
                raw_query: input.raw_query,
                trigger: input.trigger,
                terms: input.terms,
                limit: input.limit,
            };
            let items = handle_query(&request, &WasmHost)?;
            Ok(items.into_iter().map(map_item).collect())
        }

        fn execute(action_id: String, payload: String) -> Result<ActionOutcome, String> {
            let outcome = handle_execute(&action_id, &payload, &WasmHost)?;
            Ok(map_outcome(outcome))
        }
    }

    struct WasmHost;

    impl PluginHost for WasmHost {
        fn is_canceled(&self) -> bool {
            draki::spark_plugin::host::is_canceled()
        }

        fn kv_get(&self, key: &str) -> Option<String> {
            draki::spark_plugin::host::kv_get(key)
        }

        fn kv_set(&self, key: &str, value: &str) -> Result<(), String> {
            draki::spark_plugin::host::kv_set(key, value)
        }
    }

    fn map_item(item: super::Item) -> ResultItem {
        ResultItem {
            id: item.id,
            title: item.title,
            subtitle: item.subtitle,
            icon_key: item.icon_key,
            badge: item.badge,
            path: item.path,
            preview_text: item.preview_text,
            autocomplete: item.autocomplete,
            score: item.score,
            primary_action: map_action(item.primary_action),
            secondary_actions: item.secondary_actions.into_iter().map(map_action).collect(),
        }
    }

    fn map_action(action: super::Action) -> ItemAction {
        ItemAction {
            id: action.id,
            label: action.label,
            shortcut_hint: action.shortcut_hint,
            kind: match action.kind {
                CoreActionKind::OpenUrl => ActionKind::OpenUrl,
                CoreActionKind::CopyText => ActionKind::CopyText,
                CoreActionKind::PluginExecute => ActionKind::PluginExecute,
            },
            target: action.target,
        }
    }

    fn map_outcome(outcome: Outcome) -> ActionOutcome {
        ActionOutcome {
            close_launcher: outcome.close_launcher,
            toast: outcome.toast,
            copy_text: outcome.copy_text,
            open_url: outcome.open_url,
            replace_query: outcome.replace_query,
        }
    }

    export!(Component);
}

#[cfg(test)]
mod tests {
    use super::*;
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
        let items = handle_query(&request(Some("gpt"), "@o3 explain rust lifetimes"), &host)
            .expect("query");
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
        let claude =
            handle_query(&request(Some("claude"), "ship the plugin"), &host).expect("claude");
        assert_eq!(claude[0].id, "ai:claude-sonnet");
        assert_eq!(claude[1].id, "ai:claude-opus");
        assert_eq!(claude.len(), 2);

        let grok = handle_query(&request(None, "grok trace the host"), &host).expect("grok");
        assert_eq!(grok[0].id, "ai:grok-4.7");
        assert_eq!(
            grok[0].primary_action.target,
            "https://grok.com/?q=trace%20the%20host"
        );

        let gemini =
            handle_query(&request(Some("gemini"), "draw a diagram"), &host).expect("gemini");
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

        let claude =
            handle_query(&request(Some("claude"), "review this diff"), &host).expect("claude");
        assert_eq!(claude[0].id, "ai:claude-sonnet");

        let gpt = handle_query(&request(Some("gpt"), "review this diff"), &host).expect("gpt");
        assert_eq!(gpt[0].id, "ai:grok-4.7");
    }

    #[test]
    fn encodes_reserved_characters_and_unicode() {
        let host = MemHost::new();
        let items =
            handle_query(&request(Some("gpt"), "@gpt-4o a b&c=d 你好"), &host).expect("query");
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
        let items =
            handle_query(&request(Some("gpt"), "@not-a-model hello"), &host).expect("query");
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
}
