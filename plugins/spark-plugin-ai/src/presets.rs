pub(crate) const QUICK_AI_ACTION_ID: &str = "quick_ai";
pub(crate) const OPEN_GEMINI_ACTION_ID: &str = "open_gemini";
pub(crate) const GEMINI_APP_URL: &str = "https://gemini.google.com/app";

pub(crate) const DEFAULT_AI_SYSTEM_PROMPT: &str = "You are Spark Quick AI, a fast desktop assistant. Give accurate, direct, well-structured answers without filler.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PresetCommand {
    Fix,
    Summarize,
    Explain,
    Translate,
    Concise,
}

impl PresetCommand {
    pub(crate) const ALL: [Self; 5] = [
        Self::Fix,
        Self::Summarize,
        Self::Explain,
        Self::Translate,
        Self::Concise,
    ];

    pub(crate) const fn id(self) -> &'static str {
        match self {
            Self::Fix => "fix",
            Self::Summarize => "summarize",
            Self::Explain => "explain",
            Self::Translate => "translate",
            Self::Concise => "concise",
        }
    }

    pub(crate) const fn title(self) -> &'static str {
        match self {
            Self::Fix => "Fix Grammar",
            Self::Summarize => "Summarize",
            Self::Explain => "Explain Code",
            Self::Translate => "Translate",
            Self::Concise => "Make Concise",
        }
    }

    pub(crate) const fn description(self) -> &'static str {
        match self {
            Self::Fix => "Correct grammar, spelling, and phrasing on selection or clipboard",
            Self::Summarize => "Distill selection, clipboard, or query into crisp key takeaways",
            Self::Explain => "Explain code or technical concepts step by step",
            Self::Translate => "Translate text cleanly while preserving tone and formatting",
            Self::Concise => "Tighten wording and remove fluff without losing facts",
        }
    }

    pub(crate) const fn system_prompt(self) -> &'static str {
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

    pub(crate) const fn user_instruction(self) -> &'static str {
        match self {
            Self::Fix => "Fix the grammar, spelling, and phrasing of the following text:",
            Self::Summarize => "Summarize the following content:",
            Self::Explain => "Explain the following code or technical snippet:",
            Self::Translate => "Translate the following text:",
            Self::Concise => "Rewrite the following text to be much more concise:",
        }
    }

    pub(crate) fn from_keyword(token: &str) -> Option<Self> {
        match token.trim().to_ascii_lowercase().as_str() {
            "fix" => Some(Self::Fix),
            "summarize" => Some(Self::Summarize),
            "explain" => Some(Self::Explain),
            "translate" => Some(Self::Translate),
            "concise" => Some(Self::Concise),
            _ => None,
        }
    }

    pub(crate) fn format_web_prompt(self, inline_input: &str) -> String {
        let trimmed = inline_input.trim();
        if trimmed.is_empty() {
            String::new()
        } else {
            format!("{}\n\n{trimmed}", self.user_instruction())
        }
    }
}

/// Structured JSON payload consumed by the host streaming Quick AI pane.
///
/// Uses a zero-dependency RFC-8259 encoder/decoder to keep the Wasm binary tiny
/// and avoid extra lockfile dependencies.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct QuickAiPayload {
    pub(crate) command: Option<String>,
    pub(crate) title: String,
    pub(crate) prompt: String,
    pub(crate) effective_prompt: String,
    pub(crate) system_prompt: String,
    pub(crate) use_context: bool,
    pub(crate) model_hint: Option<String>,
}

impl QuickAiPayload {
    pub(crate) fn for_preset(
        preset: PresetCommand,
        inline_input: &str,
        model_hint: Option<String>,
    ) -> Self {
        let clean = inline_input.trim();
        Self {
            command: Some(preset.id().to_string()),
            title: preset.title().to_string(),
            prompt: clean.to_string(),
            effective_prompt: preset.format_web_prompt(clean),
            system_prompt: preset.system_prompt().to_string(),
            use_context: true,
            model_hint,
        }
    }

    pub(crate) fn for_prompt(prompt: &str, model_hint: Option<String>) -> Self {
        let clean = prompt.trim();
        Self {
            command: None,
            title: "Quick AI".to_string(),
            prompt: clean.to_string(),
            effective_prompt: clean.to_string(),
            system_prompt: DEFAULT_AI_SYSTEM_PROMPT.to_string(),
            use_context: clean.is_empty(),
            model_hint,
        }
    }

    pub(crate) fn to_json(&self) -> String {
        let mut out = String::with_capacity(256);
        out.push('{');
        push_opt_str_field(&mut out, "command", self.command.as_deref(), true);
        push_str_field(&mut out, "title", &self.title);
        push_str_field(&mut out, "prompt", &self.prompt);
        push_str_field(&mut out, "effective_prompt", &self.effective_prompt);
        push_str_field(&mut out, "system_prompt", &self.system_prompt);
        out.push_str(",\"use_context\":");
        out.push_str(if self.use_context { "true" } else { "false" });
        push_opt_str_field(&mut out, "model_hint", self.model_hint.as_deref(), false);
        out.push('}');
        out
    }

    pub(crate) fn from_json(raw: &str) -> Result<Self, String> {
        let mut cursor = raw.trim();
        cursor = cursor
            .strip_prefix('{')
            .ok_or_else(|| "expected JSON object".to_string())?
            .trim_start();

        let mut command = None;
        let mut title = None;
        let mut prompt = None;
        let mut effective_prompt = None;
        let mut system_prompt = None;
        let mut use_context = None;
        let mut model_hint = None;

        if let Some(rest) = cursor.strip_prefix('}') {
            if !rest.trim().is_empty() {
                return Err("trailing characters after JSON object".to_string());
            }
        } else {
            loop {
                let (key, after_key) = parse_json_str(cursor)?;
                cursor = after_key
                    .trim_start()
                    .strip_prefix(':')
                    .ok_or_else(|| "expected ':' after key".to_string())?
                    .trim_start();
                match key.as_str() {
                    "command" => {
                        let (val, rest) = parse_opt_json_str(cursor)?;
                        command = val;
                        cursor = rest;
                    }
                    "title" => {
                        let (val, rest) = parse_json_str(cursor)?;
                        title = Some(val);
                        cursor = rest;
                    }
                    "prompt" => {
                        let (val, rest) = parse_json_str(cursor)?;
                        prompt = Some(val);
                        cursor = rest;
                    }
                    "effective_prompt" => {
                        let (val, rest) = parse_json_str(cursor)?;
                        effective_prompt = Some(val);
                        cursor = rest;
                    }
                    "system_prompt" => {
                        let (val, rest) = parse_json_str(cursor)?;
                        system_prompt = Some(val);
                        cursor = rest;
                    }
                    "use_context" => {
                        let (val, rest) = parse_json_bool(cursor)?;
                        use_context = Some(val);
                        cursor = rest;
                    }
                    "model_hint" => {
                        let (val, rest) = parse_opt_json_str(cursor)?;
                        model_hint = val;
                        cursor = rest;
                    }
                    other => return Err(format!("unknown QuickAiPayload field `{other}`")),
                }
                cursor = cursor.trim_start();
                if let Some(rest) = cursor.strip_prefix(',') {
                    cursor = rest.trim_start();
                    continue;
                }
                let rest = cursor
                    .strip_prefix('}')
                    .ok_or_else(|| "expected ',' or '}'".to_string())?;
                if !rest.trim().is_empty() {
                    return Err("trailing characters after JSON object".to_string());
                }
                break;
            }
        }

        Ok(Self {
            command,
            title: title.ok_or_else(|| "missing `title`".to_string())?,
            prompt: prompt.ok_or_else(|| "missing `prompt`".to_string())?,
            effective_prompt: effective_prompt
                .ok_or_else(|| "missing `effective_prompt`".to_string())?,
            system_prompt: system_prompt.ok_or_else(|| "missing `system_prompt`".to_string())?,
            use_context: use_context.ok_or_else(|| "missing `use_context`".to_string())?,
            model_hint,
        })
    }
}

pub(crate) fn split_preset_command(prompt: &str) -> Option<(PresetCommand, String)> {
    let trimmed = prompt.trim();
    if trimmed.is_empty() {
        return None;
    }
    let (first, rest) = match trimmed.split_once(char::is_whitespace) {
        Some((head, tail)) => (head.trim(), tail.trim()),
        None => (trimmed, ""),
    };
    let preset = PresetCommand::from_keyword(first)?;
    Some((preset, rest.to_string()))
}

fn push_str_field(out: &mut String, key: &str, value: &str) {
    out.push_str(",\"");
    out.push_str(key);
    out.push_str("\":");
    push_json_str(out, value);
}

fn push_opt_str_field(out: &mut String, key: &str, value: Option<&str>, first: bool) {
    if !first {
        out.push(',');
    }
    out.push('"');
    out.push_str(key);
    out.push_str("\":");
    match value {
        Some(text) => push_json_str(out, text),
        None => out.push_str("null"),
    }
}

fn push_json_str(out: &mut String, value: &str) {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    out.push('"');
    for ch in value.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\x08' => out.push_str("\\b"),
            '\x0c' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let code = c as u8;
                out.push_str("\\u00");
                out.push(char::from(HEX[usize::from(code >> 4)]));
                out.push(char::from(HEX[usize::from(code & 0x0f)]));
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

fn parse_opt_json_str(input: &str) -> Result<(Option<String>, &str), String> {
    if let Some(rest) = input.strip_prefix("null") {
        return Ok((None, rest));
    }
    let (val, rest) = parse_json_str(input)?;
    Ok((Some(val), rest))
}

fn parse_json_bool(input: &str) -> Result<(bool, &str), String> {
    if let Some(rest) = input.strip_prefix("true") {
        Ok((true, rest))
    } else if let Some(rest) = input.strip_prefix("false") {
        Ok((false, rest))
    } else {
        Err("expected boolean".to_string())
    }
}

fn parse_json_str(input: &str) -> Result<(String, &str), String> {
    let mut chars = input
        .strip_prefix('"')
        .ok_or_else(|| "expected string".to_string())?
        .char_indices();
    let mut out = String::new();
    while let Some((idx, ch)) = chars.next() {
        match ch {
            '"' => return Ok((out, &input[idx + 2..])),
            '\\' => {
                let (_, esc) = chars
                    .next()
                    .ok_or_else(|| "unterminated escape".to_string())?;
                match esc {
                    '"' | '\\' | '/' => out.push(esc),
                    'b' => out.push('\x08'),
                    'f' => out.push('\x0c'),
                    'n' => out.push('\n'),
                    'r' => out.push('\r'),
                    't' => out.push('\t'),
                    'u' => {
                        let mut hex = String::with_capacity(4);
                        for _ in 0..4 {
                            let (_, h) = chars
                                .next()
                                .ok_or_else(|| "incomplete unicode escape".to_string())?;
                            hex.push(h);
                        }
                        let code = u32::from_str_radix(&hex, 16)
                            .map_err(|_| "invalid unicode escape".to_string())?;
                        let decoded = char::from_u32(code)
                            .ok_or_else(|| "surrogate unicode escape".to_string())?;
                        out.push(decoded);
                    }
                    _ => return Err(format!("invalid escape `\\{esc}`")),
                }
            }
            c => out.push(c),
        }
    }
    Err("unterminated JSON string".to_string())
}
