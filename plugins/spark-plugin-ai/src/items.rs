use crate::model::*;

pub(crate) fn make_item(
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
        Provider::Gemini => "gemini.google.com/app · copy prompt to paste".to_string(),
        Provider::Perplexity => "perplexity.ai/search".to_string(),
    }
}

pub(crate) fn secondary_actions(model: &Model, prompt: &str) -> Vec<Action> {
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
        Provider::Gemini => "https://gemini.google.com/app".to_string(),
        Provider::Perplexity if prompt.is_empty() => "https://www.perplexity.ai/".to_string(),
        Provider::Perplexity => {
            format!("https://www.perplexity.ai/search?q={encoded_prompt}")
        }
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
