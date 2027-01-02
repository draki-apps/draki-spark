use crate::model::*;
use crate::presets::{
    GEMINI_APP_URL, OPEN_GEMINI_ACTION_ID, PresetCommand, QUICK_AI_ACTION_ID, QuickAiPayload,
};

pub(crate) fn make_preset_item(
    preset: PresetCommand,
    inline_input: &str,
    keyword: &str,
    default_chatgpt_model: &str,
    model_hint: Option<&str>,
    score: i64,
) -> Item {
    let trimmed = inline_input.trim();
    let title = if trimmed.is_empty() {
        format!("Quick AI · {}", preset.title())
    } else {
        format!("Quick AI · {}: {trimmed}", preset.title())
    };
    let subtitle = if trimmed.is_empty() {
        format!(
            "{} · Tab inserts {} {}",
            preset.description(),
            keyword,
            preset.id()
        )
    } else {
        "Stream inline in Spark · Browser fallbacks in Actions".to_string()
    };
    let autocomplete = trimmed
        .is_empty()
        .then(|| format!("{keyword} {} ", preset.id()));
    let web_prompt = preset.format_web_prompt(trimmed);
    let preview_text = if web_prompt.is_empty() {
        Some(preset.description().to_string())
    } else {
        Some(web_prompt.clone())
    };
    let payload = QuickAiPayload::for_preset(preset, trimmed, model_hint.map(str::to_owned));

    Item {
        id: format!("ai:quick:{}", preset.id()),
        title,
        subtitle,
        icon_key: "sparkle".to_string(),
        badge: Some("Quick AI".to_string()),
        path: None,
        preview_text,
        autocomplete,
        score,
        primary_action: Action {
            id: QUICK_AI_ACTION_ID.to_string(),
            label: "Ask Quick AI".to_string(),
            shortcut_hint: String::new(),
            kind: ActionKind::PluginExecute,
            target: payload.to_json(),
        },
        secondary_actions: browser_fallback_actions(&web_prompt, default_chatgpt_model),
    }
}

pub(crate) fn make_quick_prompt_item(
    prompt: &str,
    default_chatgpt_model: &str,
    model_hint: Option<&str>,
    score: i64,
) -> Item {
    let clean = prompt.trim();
    let payload = QuickAiPayload::for_prompt(clean, model_hint.map(str::to_owned));

    Item {
        id: "ai:quick:ask".to_string(),
        title: format!("Quick AI: {clean}"),
        subtitle: "Stream inline in Spark · Browser fallbacks in Actions".to_string(),
        icon_key: "sparkle".to_string(),
        badge: Some("Quick AI".to_string()),
        path: None,
        preview_text: Some(clean.to_string()),
        autocomplete: None,
        score,
        primary_action: Action {
            id: QUICK_AI_ACTION_ID.to_string(),
            label: "Ask Quick AI".to_string(),
            shortcut_hint: String::new(),
            kind: ActionKind::PluginExecute,
            target: payload.to_json(),
        },
        secondary_actions: browser_fallback_actions(clean, default_chatgpt_model),
    }
}

pub(crate) fn make_item(
    model: &Model,
    parsed: &ParsedQuery,
    saved: Option<&Model>,
    index: usize,
    top_explicit: bool,
) -> Item {
    let effective_prompt = web_prompt_for_parsed(parsed);
    let prompt = effective_prompt.as_str();
    let display_prompt = parsed.prompt.trim();

    let title = if display_prompt.is_empty() {
        model.browse_title.to_string()
    } else {
        format!("{}: {display_prompt}", model.session_prefix)
    };
    let autocomplete = if display_prompt.is_empty() {
        Some(format!("{} {} ", parsed.keyword, model.autocomplete_token))
    } else {
        None
    };
    let badge = is_global_default(model, saved).then(|| "Default".to_string());
    let preview_text = (!prompt.is_empty()).then(|| prompt.to_string());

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
        primary_action: primary_web_action(model, prompt),
        secondary_actions: secondary_actions(model, parsed, prompt),
    }
}

pub(crate) fn primary_web_action(model: &Model, prompt: &str) -> Action {
    if model.provider == Provider::Gemini && !prompt.is_empty() {
        return gemini_prompt_action("Open Session", prompt);
    }
    Action {
        id: format!("open-{}", model.id),
        label: "Open Session".to_string(),
        shortcut_hint: String::new(),
        kind: ActionKind::OpenUrl,
        target: session_url(model, prompt),
    }
}

pub(crate) fn gemini_prompt_action(label: &str, prompt: &str) -> Action {
    let trimmed = prompt.trim();
    if trimmed.is_empty() {
        Action {
            id: "open-gemini-web".to_string(),
            label: label.to_string(),
            shortcut_hint: String::new(),
            kind: ActionKind::OpenUrl,
            target: GEMINI_APP_URL.to_string(),
        }
    } else {
        Action {
            id: OPEN_GEMINI_ACTION_ID.to_string(),
            label: label.to_string(),
            shortcut_hint: String::new(),
            kind: ActionKind::PluginExecute,
            target: trimmed.to_string(),
        }
    }
}

pub(crate) fn browser_fallback_actions(prompt: &str, chatgpt_model_id: &str) -> Vec<Action> {
    let encoded = encode_query_component(prompt);
    let encoded_model = encode_query_component(chatgpt_model_id);
    let chatgpt_url = if prompt.is_empty() {
        format!("https://chatgpt.com/?model={encoded_model}")
    } else {
        format!("https://chatgpt.com/?q={encoded}&model={encoded_model}")
    };
    let claude_url = if prompt.is_empty() {
        "https://claude.ai/new".to_string()
    } else {
        format!("https://claude.ai/new?q={encoded}")
    };
    let perplexity_url = if prompt.is_empty() {
        "https://www.perplexity.ai/".to_string()
    } else {
        format!("https://www.perplexity.ai/search?q={encoded}")
    };

    let mut actions = vec![
        Action {
            id: "open-chatgpt-web".to_string(),
            label: "Open in ChatGPT".to_string(),
            shortcut_hint: String::new(),
            kind: ActionKind::OpenUrl,
            target: chatgpt_url,
        },
        Action {
            id: "open-claude-web".to_string(),
            label: "Open in Claude".to_string(),
            shortcut_hint: String::new(),
            kind: ActionKind::OpenUrl,
            target: claude_url,
        },
        Action {
            id: "open-perplexity-web".to_string(),
            label: "Open in Perplexity".to_string(),
            shortcut_hint: String::new(),
            kind: ActionKind::OpenUrl,
            target: perplexity_url,
        },
        gemini_prompt_action("Open in Gemini", prompt),
    ];
    if !prompt.is_empty() {
        actions.push(Action {
            id: "copy_prompt".to_string(),
            label: "Copy Prompt".to_string(),
            shortcut_hint: String::new(),
            kind: ActionKind::CopyText,
            target: prompt.to_string(),
        });
    }
    actions
}

pub(crate) fn is_global_default(model: &Model, saved: Option<&Model>) -> bool {
    match saved {
        Some(saved) => saved.id == model.id,
        None => model.id == BUILTIN_DEFAULT_MODEL,
    }
}

pub(crate) fn subtitle(model: &Model, prompt: &str) -> String {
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
        Provider::Gemini => "gemini.google.com/app · copies prompt & opens Gemini".to_string(),
        Provider::Perplexity => "perplexity.ai/search".to_string(),
    }
}

pub(crate) fn secondary_actions(model: &Model, parsed: &ParsedQuery, prompt: &str) -> Vec<Action> {
    let mut actions = Vec::with_capacity(3);
    if !prompt.is_empty() {
        let payload = match parsed.preset {
            Some((preset, ref arg)) => {
                QuickAiPayload::for_preset(preset, arg, Some(model.id.to_string()))
            }
            None => QuickAiPayload::for_prompt(prompt, Some(model.id.to_string())),
        };
        actions.push(Action {
            id: QUICK_AI_ACTION_ID.to_string(),
            label: "Ask Quick AI".to_string(),
            shortcut_hint: String::new(),
            kind: ActionKind::PluginExecute,
            target: payload.to_json(),
        });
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

pub(crate) fn web_prompt_for_parsed(parsed: &ParsedQuery) -> String {
    match parsed.preset {
        Some((preset, ref arg)) => preset.format_web_prompt(arg),
        None => parsed.prompt.trim().to_string(),
    }
}

pub(crate) fn item_score(index: usize, top_explicit: bool) -> i64 {
    if index == 0 && top_explicit {
        10_000
    } else {
        9_000 - index as i64
    }
}

pub(crate) fn session_url(model: &Model, prompt: &str) -> String {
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
        Provider::Gemini => GEMINI_APP_URL.to_string(),
        Provider::Perplexity if prompt.is_empty() => "https://www.perplexity.ai/".to_string(),
        Provider::Perplexity => format!("https://www.perplexity.ai/search?q={encoded_prompt}"),
    }
}

pub(crate) fn encode_query_component(value: &str) -> String {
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
