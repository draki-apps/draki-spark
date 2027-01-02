use crate::items::{make_item, make_preset_item, make_quick_prompt_item};
use crate::model::*;
use crate::presets::{
    GEMINI_APP_URL, OPEN_GEMINI_ACTION_ID, PresetCommand, QUICK_AI_ACTION_ID, QuickAiPayload,
    split_preset_command,
};

pub(crate) fn plugin_metadata() -> PluginMetadata {
    PluginMetadata {
        id: "ai",
        name: "AI Chat & Models",
        version: env!("CARGO_PKG_VERSION"),
        description: "Run Quick AI commands (fix, summarize, explain, translate, concise) inline or open AI chat sessions",
        default_trigger: "gpt",
        icon_key: "sparkle",
        accent_hex: "#10A37F",
        placeholder: "Ask Quick AI, type fix/summarize/explain/translate/concise, or @model <prompt>...",
    }
}

pub(crate) fn handle_query(
    input: &QueryRequest,
    host: &dyn PluginHost,
) -> Result<Vec<Item>, String> {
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
        if !matches!(parsed.scope, Some(Provider::Grok | Provider::Perplexity)) {
            parsed.preset = split_preset_command(&parsed.prompt);
        }
        models = select_models(&parsed, saved);
    }

    let chatgpt_model = default_chatgpt_model_id(saved);
    let top_explicit = explicit_top_match(&parsed, &models);
    let model_hint = models.first().map(|model| model.id);

    let mut items = Vec::with_capacity(models.len().saturating_add(PresetCommand::ALL.len()));
    append_quick_ai_items(&mut items, &parsed, chatgpt_model, model_hint);

    for (index, model) in models.iter().enumerate() {
        items.push(make_item(model, &parsed, saved, index, top_explicit));
    }

    let limit = input.limit as usize;
    if items.len() > limit {
        items.truncate(limit);
    }
    Ok(items)
}

fn append_quick_ai_items(
    items: &mut Vec<Item>,
    parsed: &ParsedQuery,
    chatgpt_model: &str,
    model_hint: Option<&str>,
) {
    if parsed.model_filter.is_some() && parsed.prompt.is_empty() {
        return;
    }
    if matches!(parsed.scope, Some(Provider::Grok | Provider::Perplexity)) {
        return;
    }

    if let Some((preset, ref inline_arg)) = parsed.preset {
        let hint = (parsed.scope.is_some() || parsed.model_filter.is_some())
            .then_some(model_hint)
            .flatten();
        items.push(make_preset_item(
            preset,
            inline_arg,
            &parsed.keyword,
            chatgpt_model,
            hint,
            10_500,
        ));
        return;
    }

    if !parsed.prompt.is_empty() {
        if parsed.scope.is_none() && parsed.model_filter.is_none() {
            items.push(make_quick_prompt_item(
                &parsed.prompt,
                chatgpt_model,
                None,
                10_500,
            ));
        }
        return;
    }

    if parsed.scope.is_none() && parsed.model_filter.is_none() {
        for (idx, preset) in PresetCommand::ALL.iter().copied().enumerate() {
            items.push(make_preset_item(
                preset,
                "",
                &parsed.keyword,
                chatgpt_model,
                None,
                9_500 - idx as i64,
            ));
        }
    }
}

pub(crate) fn handle_execute(
    action_id: &str,
    payload: &str,
    host: &dyn PluginHost,
) -> Result<Outcome, String> {
    if host.is_canceled() {
        return Ok(Outcome::default());
    }
    match action_id {
        "set_default_model" => {
            let model =
                resolve_model(payload).ok_or_else(|| format!("unknown model `{payload}`"))?;
            host.kv_set(DEFAULT_MODEL_KEY, model.id)?;
            Ok(Outcome {
                close_launcher: false,
                toast: Some(format!("Default AI model set to {}", model.browse_title)),
                copy_text: None,
                open_url: None,
                replace_query: None,
            })
        }
        OPEN_GEMINI_ACTION_ID => {
            let trimmed = payload.trim();
            let (copy_text, toast) = if trimmed.is_empty() {
                (None, None)
            } else {
                (
                    Some(trimmed.to_string()),
                    Some("Prompt copied — paste into Gemini".to_string()),
                )
            };
            Ok(Outcome {
                close_launcher: true,
                toast,
                copy_text,
                open_url: Some(GEMINI_APP_URL.to_string()),
                replace_query: None,
            })
        }
        QUICK_AI_ACTION_ID => {
            let parsed = QuickAiPayload::from_json(payload)
                .map_err(|err| format!("invalid Quick AI payload: {err}"))?;
            let toast = if parsed.title == "Quick AI" {
                "Quick AI".to_string()
            } else {
                format!("Quick AI: {}", parsed.title)
            };
            Ok(Outcome {
                close_launcher: false,
                toast: Some(toast),
                copy_text: None,
                open_url: None,
                replace_query: None,
            })
        }
        _ => Err(format!("unknown action `{action_id}`")),
    }
}

pub(crate) fn parse_query(input: &QueryRequest) -> ParsedQuery {
    let (keyword, body) = resolve_keyword_and_body(input);
    let body = body.trim().to_string();
    let (model_filter, prompt) = split_model_filter(&body);
    let scope = scope_for(&keyword);
    let preset = if matches!(scope, Some(Provider::Grok | Provider::Perplexity)) {
        None
    } else {
        split_preset_command(&prompt)
    };
    ParsedQuery {
        scope,
        keyword,
        model_filter,
        preset,
        prompt,
        body,
    }
}

pub(crate) fn resolve_keyword_and_body(input: &QueryRequest) -> (String, String) {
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

pub(crate) fn split_leading_trigger(text: &str) -> Option<(String, String)> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    let (first, rest) = match text.split_once(char::is_whitespace) {
        Some((first, rest)) => (first, rest.trim()),
        None => (text, ""),
    };
    let keyword = first.to_ascii_lowercase();
    is_ai_trigger(&keyword).then(|| (keyword, rest.to_string()))
}

pub(crate) fn split_model_filter(body: &str) -> (Option<String>, String) {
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

pub(crate) fn is_ai_trigger(keyword: &str) -> bool {
    TRIGGERS.contains(&keyword)
}

pub(crate) fn scope_for(keyword: &str) -> Option<Provider> {
    match keyword {
        "claude" => Some(Provider::Claude),
        "grok" => Some(Provider::Grok),
        "gemini" => Some(Provider::Gemini),
        "pplx" => Some(Provider::Perplexity),
        _ => None,
    }
}

pub(crate) fn saved_default(host: &dyn PluginHost) -> Option<&'static Model> {
    let value = host.kv_get(DEFAULT_MODEL_KEY)?;
    resolve_model(value.trim())
}

fn default_chatgpt_model_id(saved: Option<&Model>) -> &'static str {
    match saved {
        Some(model) if model.provider == Provider::ChatGpt => model.id,
        _ => BUILTIN_DEFAULT_MODEL,
    }
}

pub(crate) fn resolve_model(token: &str) -> Option<&'static Model> {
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

pub(crate) fn select_models(parsed: &ParsedQuery, saved: Option<&Model>) -> Vec<&'static Model> {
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

pub(crate) fn effective_default(
    scope: Option<Provider>,
    saved: Option<&Model>,
) -> Option<&'static Model> {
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

pub(crate) fn order_with_default(
    ids: &[&str],
    preferred: Option<&'static Model>,
) -> Vec<&'static Model> {
    let mut ordered = Vec::with_capacity(ids.len().saturating_add(1));
    if let Some(model) = preferred {
        ordered.push(model);
    }
    for id in ids {
        if preferred.is_some_and(|model| model.id == *id) {
            continue;
        }
        if let Some(model) = model_by_id(id)
            && !ordered.iter().any(|existing| existing.id == model.id)
        {
            ordered.push(model);
        }
    }
    ordered
}

pub(crate) fn model_by_id(id: &str) -> Option<&'static Model> {
    MODELS
        .iter()
        .find(|model| model.id.eq_ignore_ascii_case(id))
}

pub(crate) fn match_quality(model: &Model, filter: &str) -> Option<u8> {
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
    if starts_with_ascii_icase(model.id, filter)
        || model
            .aliases
            .iter()
            .any(|alias| starts_with_ascii_icase(alias, filter))
    {
        return Some(1);
    }
    None
}

fn starts_with_ascii_icase(hay: &str, needle: &str) -> bool {
    hay.as_bytes()
        .get(..needle.len())
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case(needle.as_bytes()))
}

pub(crate) fn rank(model: &Model, filter: &str, saved: Option<&Model>) -> (u8, u8, u16) {
    let quality = match_quality(model, filter).unwrap_or(u8::MAX);
    let default_penalty = u8::from(!saved.is_some_and(|saved| saved.id == model.id));
    (quality, default_penalty, model.index)
}

pub(crate) fn explicit_top_match(parsed: &ParsedQuery, models: &[&Model]) -> bool {
    let Some(filter) = parsed.model_filter.as_deref() else {
        return false;
    };
    match models {
        [_] => true,
        [first, ..] => model_is_exact(first, filter),
        [] => false,
    }
}

pub(crate) fn model_is_exact(model: &Model, filter: &str) -> bool {
    match_quality(model, filter) == Some(0)
}
