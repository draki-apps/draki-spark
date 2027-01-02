use serde::{Deserialize, Serialize};

use super::config::AiCustomCommand;
use super::error::AiError;

/// Plugin action ID used by `spark-plugin-ai` for host Quick AI streaming items.
pub const QUICK_AI_ACTION_ID: &str = "quick_ai";

/// Default concise system prompt for ad-hoc `gpt <prompt>` queries.
pub const DEFAULT_AI_SYSTEM_PROMPT: &str = "You are Spark Quick AI, a fast desktop assistant. Give accurate, direct, well-structured answers without filler.";

/// Built-in Quick AI preset commands (`fix`, `summarize`, `explain`, `translate`, `concise`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AiPresetCommand {
    Fix,
    Summarize,
    Explain,
    Translate,
    Concise,
}

impl AiPresetCommand {
    pub const ALL: [Self; 5] = [
        Self::Fix,
        Self::Summarize,
        Self::Explain,
        Self::Translate,
        Self::Concise,
    ];

    pub const fn id(self) -> &'static str {
        match self {
            Self::Fix => "fix",
            Self::Summarize => "summarize",
            Self::Explain => "explain",
            Self::Translate => "translate",
            Self::Concise => "concise",
        }
    }

    pub const fn title(self) -> &'static str {
        match self {
            Self::Fix => "Fix Grammar",
            Self::Summarize => "Summarize",
            Self::Explain => "Explain Code",
            Self::Translate => "Translate",
            Self::Concise => "Make Concise",
        }
    }

    pub const fn description(self) -> &'static str {
        match self {
            Self::Fix => "Correct grammar, spelling, and punctuation while preserving voice",
            Self::Summarize => "Distill key takeaways into crisp bullet points",
            Self::Explain => "Explain how code or technical text works step by step",
            Self::Translate => "Translate between English and Chinese (or target language)",
            Self::Concise => "Tighten wording and cut fluff while keeping every fact",
        }
    }

    pub const fn system_prompt(self) -> &'static str {
        match self {
            Self::Fix => {
                "You are an expert copy editor. Fix grammar, spelling, punctuation, and awkward phrasing while preserving the original meaning, tone, and formatting. Output only the corrected text."
            }
            Self::Summarize => {
                "You are a precise technical summarizer. Summarize the provided content into clear, high-signal bullet points covering the core facts, decisions, and action items."
            }
            Self::Explain => {
                "You are a senior staff engineer. Explain the provided code or technical concept clearly: state what it does, walk through key mechanisms, and call out subtle edge cases."
            }
            Self::Translate => {
                "You are a professional bilingual translator. If the input is primarily Chinese, translate it into natural idiomatic English; otherwise translate it into natural Simplified Chinese unless another target language is requested. Output only the translation."
            }
            Self::Concise => {
                "You are a ruthless editor. Rewrite the text to be direct, tight, and concise while preserving every essential fact and technical detail. Output only the tightened text."
            }
        }
    }

    pub const fn user_instruction(self) -> &'static str {
        match self {
            Self::Fix => "Fix the grammar, spelling, and phrasing of the following text:",
            Self::Summarize => "Summarize the following content:",
            Self::Explain => "Explain the following code or technical snippet:",
            Self::Translate => "Translate the following text:",
            Self::Concise => "Rewrite the following text to be much more concise:",
        }
    }

    pub fn from_keyword(token: &str) -> Option<Self> {
        match token.trim().to_ascii_lowercase().as_str() {
            "fix" | "grammar" | "proofread" => Some(Self::Fix),
            "summarize" | "summary" | "tldr" => Some(Self::Summarize),
            "explain" => Some(Self::Explain),
            "translate" | "tr" => Some(Self::Translate),
            "concise" | "shorten" | "tighten" => Some(Self::Concise),
            _ => None,
        }
    }

    pub fn build_prompt(self, context: &AiInputContext) -> Result<AiResolvedPrompt, AiError> {
        let (body, source) = resolve_target_input(context)?;
        let user_prompt = format!("{}\n\n{body}", self.user_instruction());
        Ok(AiResolvedPrompt {
            command_id: Some(self.id().to_string()),
            title: self.title().to_string(),
            system_prompt: self.system_prompt().to_string(),
            user_prompt,
            source,
        })
    }
}

/// Origin of the input text incorporated into a Quick AI prompt.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AiInputSource {
    InlineQuery,
    Selection,
    Clipboard,
    InlineWithSelection,
}

/// Input sources available when assembling a Quick AI prompt.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AiInputContext {
    pub inline_query: String,
    pub selection: Option<String>,
    pub clipboard: Option<String>,
}

impl AiInputContext {
    pub fn from_inline(query: impl Into<String>) -> Self {
        Self {
            inline_query: query.into(),
            selection: None,
            clipboard: None,
        }
    }
}

/// Fully constructed system + user prompt pair ready for [`super::stream_completion`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AiResolvedPrompt {
    pub command_id: Option<String>,
    pub title: String,
    pub system_prompt: String,
    pub user_prompt: String,
    pub source: AiInputSource,
}

/// Structured JSON payload emitted by `spark-plugin-ai` for the host streaming pane.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuickAiPayload {
    pub command: Option<String>,
    pub title: String,
    pub prompt: String,
    pub effective_prompt: String,
    pub system_prompt: String,
    pub use_context: bool,
    pub model_hint: Option<String>,
}

pub fn build_custom_command_prompt(
    command: &AiCustomCommand,
    context: &AiInputContext,
) -> Result<AiResolvedPrompt, AiError> {
    let (target, source) = resolve_target_input(context)?;
    let system_prompt = if command.system_prompt.trim().is_empty() {
        DEFAULT_AI_SYSTEM_PROMPT.to_string()
    } else {
        command.system_prompt.trim().to_string()
    };

    let template = command.user_prompt_template.trim();
    let selection = non_empty(context.selection.as_deref()).unwrap_or(&target);
    let clipboard = non_empty(context.clipboard.as_deref()).unwrap_or(&target);
    let query = non_empty(Some(context.inline_query.as_str())).unwrap_or(&target);

    let user_prompt = if template.is_empty() {
        target
    } else if let Some(rendered) =
        render_template_single_pass(template, &target, selection, clipboard, query)
    {
        rendered
    } else {
        format!("{template}\n\n{target}")
    };

    Ok(AiResolvedPrompt {
        command_id: Some(command.id.clone()),
        title: command.name.clone(),
        system_prompt,
        user_prompt,
        source,
    })
}

fn render_template_single_pass(
    template: &str,
    input: &str,
    selection: &str,
    clipboard: &str,
    query: &str,
) -> Option<String> {
    const TOKENS: [(&str, usize); 4] = [
        ("{input}", 0),
        ("{selection}", 1),
        ("{clipboard}", 2),
        ("{query}", 3),
    ];
    let values = [input, selection, clipboard, query];
    let mut out = String::with_capacity(template.len().saturating_add(input.len()));
    let mut rest = template;
    let mut matched_any = false;

    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let after_brace = &rest[open..];
        if let Some((token, slot)) = TOKENS
            .iter()
            .copied()
            .find(|(tok, _)| after_brace.starts_with(tok))
        {
            out.push_str(values[slot]);
            rest = &after_brace[token.len()..];
            matched_any = true;
        } else {
            out.push('{');
            rest = &after_brace[1..];
        }
    }
    if !matched_any {
        return None;
    }
    out.push_str(rest);
    Some(out)
}

pub fn build_freeform_prompt(context: &AiInputContext) -> Result<AiResolvedPrompt, AiError> {
    let (user_prompt, source) = resolve_target_input(context)?;
    Ok(AiResolvedPrompt {
        command_id: None,
        title: "Quick AI".to_string(),
        system_prompt: DEFAULT_AI_SYSTEM_PROMPT.to_string(),
        user_prompt,
        source,
    })
}

/// Parses `raw_input` against built-in presets, `custom_commands`, or freeform query.
pub fn resolve_quick_ai_prompt(
    raw_input: &str,
    custom_commands: &[AiCustomCommand],
    selection: Option<&str>,
    clipboard: Option<&str>,
) -> Result<AiResolvedPrompt, AiError> {
    let trimmed = raw_input.trim();
    let (first, rest) = match trimmed.split_once(char::is_whitespace) {
        Some((head, tail)) => (head.trim(), tail.trim()),
        None => (trimmed, ""),
    };

    if !first.is_empty() {
        let sub_ctx = AiInputContext {
            inline_query: rest.to_string(),
            selection: selection.map(str::to_owned),
            clipboard: clipboard.map(str::to_owned),
        };
        if let Some(preset) = AiPresetCommand::from_keyword(first) {
            return preset.build_prompt(&sub_ctx);
        }
        if let Some(custom) = custom_commands
            .iter()
            .find(|cmd| cmd.keyword.trim().eq_ignore_ascii_case(first))
        {
            return build_custom_command_prompt(custom, &sub_ctx);
        }
    }

    let full_ctx = AiInputContext {
        inline_query: trimmed.to_string(),
        selection: selection.map(str::to_owned),
        clipboard: clipboard.map(str::to_owned),
    };
    build_freeform_prompt(&full_ctx)
}

fn resolve_target_input(context: &AiInputContext) -> Result<(String, AiInputSource), AiError> {
    let inline = non_empty(Some(context.inline_query.as_str()));
    let selection = non_empty(context.selection.as_deref());
    let clipboard = non_empty(context.clipboard.as_deref());

    match (inline, selection, clipboard) {
        (Some(query), Some(selected), _) => Ok((
            format!("{query}\n\n{selected}"),
            AiInputSource::InlineWithSelection,
        )),
        (Some(query), None, _) => Ok((query.to_string(), AiInputSource::InlineQuery)),
        (None, Some(selected), _) => Ok((selected.to_string(), AiInputSource::Selection)),
        (None, None, Some(copied)) => Ok((copied.to_string(), AiInputSource::Clipboard)),
        (None, None, None) => Err(AiError::EmptyPrompt),
    }
}

fn non_empty(value: Option<&str>) -> Option<&str> {
    value.map(str::trim).filter(|text| !text.is_empty())
}
