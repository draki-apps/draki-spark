use serde_json::{Value, json};

use super::config::{AiConfig, AiProviderKind};
use super::error::{AiError, redact_secret};

const MAX_STREAM_LINE_BYTES: usize = 1024 * 1024;
const MAX_ERROR_PREVIEW_CHARS: usize = 320;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum StreamEvent {
    Ignore,
    Delta(String),
    Done,
}

/// Byte-accurate newline framer that preserves UTF-8 codepoints split across TCP chunks.
#[derive(Debug, Default)]
pub(crate) struct LineFramer {
    pending: Vec<u8>,
}

impl LineFramer {
    pub(crate) fn push_chunk(
        &mut self,
        provider: AiProviderKind,
        chunk: &[u8],
    ) -> Result<Vec<String>, AiError> {
        if self.pending.len().saturating_add(chunk.len()) > MAX_STREAM_LINE_BYTES {
            return Err(AiError::Protocol {
                provider,
                message: format!("stream line exceeded {MAX_STREAM_LINE_BYTES} bytes"),
            });
        }
        self.pending.extend_from_slice(chunk);

        let mut lines = Vec::new();
        let mut cursor = 0;
        while let Some(offset) = self.pending[cursor..].iter().position(|&b| b == b'\n') {
            let line_end = cursor + offset;
            let raw_slice = strip_cr(&self.pending[cursor..line_end]);
            lines.push(decode_utf8_line(provider, raw_slice)?);
            cursor = line_end + 1;
        }
        if cursor > 0 {
            self.pending.drain(..cursor);
        }
        Ok(lines)
    }

    pub(crate) fn finish(&mut self, provider: AiProviderKind) -> Result<Option<String>, AiError> {
        if self.pending.is_empty() {
            return Ok(None);
        }
        let raw_slice = strip_cr(&self.pending);
        let decoded = decode_utf8_line(provider, raw_slice)?;
        self.pending.clear();
        Ok(Some(decoded))
    }
}

pub(crate) fn build_request_body(
    config: &AiConfig,
    prompt: &str,
    system_prompt: Option<&str>,
) -> Value {
    let model = config.effective_model();
    let temperature = config.clamped_temperature();
    let max_tokens = config.clamped_max_tokens();
    let system = system_prompt.map(str::trim).filter(|text| !text.is_empty());

    match config.provider {
        AiProviderKind::OpenAi | AiProviderKind::OpenRouter | AiProviderKind::OpenAiCompatible => {
            let mut messages = Vec::with_capacity(2);
            if let Some(sys) = system {
                messages.push(json!({ "role": "system", "content": sys }));
            }
            messages.push(json!({ "role": "user", "content": prompt }));
            json!({
                "model": model,
                "messages": messages,
                "temperature": temperature,
                "max_tokens": max_tokens,
                "stream": true,
            })
        }
        AiProviderKind::Anthropic => {
            let mut body = json!({
                "model": model,
                "max_tokens": max_tokens,
                "temperature": temperature,
                "messages": [{ "role": "user", "content": prompt }],
                "stream": true,
            });
            if let Some(sys) = system {
                body["system"] = Value::String(sys.to_string());
            }
            body
        }
        AiProviderKind::Gemini => {
            let mut body = json!({
                "contents": [{
                    "role": "user",
                    "parts": [{ "text": prompt }],
                }],
                "generationConfig": {
                    "temperature": temperature,
                    "maxOutputTokens": max_tokens,
                },
            });
            if let Some(sys) = system {
                body["systemInstruction"] = json!({
                    "parts": [{ "text": sys }],
                });
            }
            body
        }
        AiProviderKind::Ollama => {
            let mut messages = Vec::with_capacity(2);
            if let Some(sys) = system {
                messages.push(json!({ "role": "system", "content": sys }));
            }
            messages.push(json!({ "role": "user", "content": prompt }));
            json!({
                "model": model,
                "messages": messages,
                "stream": true,
                "options": {
                    "temperature": temperature,
                    "num_predict": max_tokens,
                },
            })
        }
    }
}

pub(crate) fn parse_stream_line(
    provider: AiProviderKind,
    line: &str,
) -> Result<StreamEvent, AiError> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return Ok(StreamEvent::Ignore);
    }
    match provider {
        AiProviderKind::Ollama => parse_ollama_ndjson(provider, trimmed),
        AiProviderKind::OpenAi | AiProviderKind::OpenRouter | AiProviderKind::OpenAiCompatible => {
            parse_sse_data(trimmed, |payload| parse_openai_sse_json(provider, payload))
        }
        AiProviderKind::Anthropic => parse_sse_data(trimmed, |payload| {
            parse_anthropic_sse_json(provider, payload)
        }),
        AiProviderKind::Gemini => {
            parse_sse_data(trimmed, |payload| parse_gemini_sse_json(provider, payload))
        }
    }
}

pub(crate) fn extract_http_error_message(
    status: u16,
    body: &[u8],
    api_key: Option<&str>,
) -> String {
    let raw_text = String::from_utf8_lossy(body);
    let parsed_msg = serde_json::from_str::<Value>(&raw_text)
        .ok()
        .and_then(|val| {
            val.get("error")
                .and_then(|err| {
                    err.as_str().map(str::to_owned).or_else(|| {
                        err.get("message")
                            .and_then(Value::as_str)
                            .map(str::to_owned)
                    })
                })
                .or_else(|| {
                    val.get("message")
                        .and_then(Value::as_str)
                        .map(str::to_owned)
                })
        });

    let candidate = parsed_msg.unwrap_or_else(|| {
        let collapsed = raw_text.split_whitespace().collect::<Vec<_>>().join(" ");
        if collapsed.is_empty() {
            format!("HTTP status {status}")
        } else {
            collapsed
        }
    });

    let truncated: String = candidate.chars().take(MAX_ERROR_PREVIEW_CHARS).collect();
    redact_secret(truncated, api_key)
}

fn parse_sse_data<F>(line: &str, parse_json: F) -> Result<StreamEvent, AiError>
where
    F: FnOnce(&str) -> Result<StreamEvent, AiError>,
{
    if line.starts_with(':')
        || line.starts_with("event:")
        || line.starts_with("id:")
        || line.starts_with("retry:")
    {
        return Ok(StreamEvent::Ignore);
    }
    let Some(rest) = line.strip_prefix("data:") else {
        return Ok(StreamEvent::Ignore);
    };
    let payload = rest.strip_prefix(' ').unwrap_or(rest).trim();
    if payload.is_empty() {
        return Ok(StreamEvent::Ignore);
    }
    if payload == "[DONE]" {
        return Ok(StreamEvent::Done);
    }
    parse_json(payload)
}

fn parse_openai_sse_json(provider: AiProviderKind, payload: &str) -> Result<StreamEvent, AiError> {
    let value = parse_json_value(provider, payload)?;
    check_embedded_error(provider, &value)?;
    let delta = value
        .get("choices")
        .and_then(Value::as_array)
        .and_then(|choices| choices.first())
        .and_then(|choice| choice.get("delta"))
        .and_then(|delta| delta.get("content"))
        .and_then(Value::as_str)
        .unwrap_or("");
    Ok(non_empty_delta(delta))
}

fn parse_anthropic_sse_json(
    provider: AiProviderKind,
    payload: &str,
) -> Result<StreamEvent, AiError> {
    let value = parse_json_value(provider, payload)?;
    check_embedded_error(provider, &value)?;
    let event_type = value.get("type").and_then(Value::as_str).unwrap_or("");
    match event_type {
        "message_stop" => Ok(StreamEvent::Done),
        "content_block_delta" => {
            let text = value
                .get("delta")
                .and_then(|delta| delta.get("text"))
                .and_then(Value::as_str)
                .unwrap_or("");
            Ok(non_empty_delta(text))
        }
        _ => Ok(StreamEvent::Ignore),
    }
}

fn parse_gemini_sse_json(provider: AiProviderKind, payload: &str) -> Result<StreamEvent, AiError> {
    let value = parse_json_value(provider, payload)?;
    check_embedded_error(provider, &value)?;
    let mut combined = String::new();
    if let Some(parts) = value
        .get("candidates")
        .and_then(Value::as_array)
        .and_then(|candidates| candidates.first())
        .and_then(|candidate| candidate.get("content"))
        .and_then(|content| content.get("parts"))
        .and_then(Value::as_array)
    {
        for part in parts {
            if let Some(text) = part.get("text").and_then(Value::as_str) {
                combined.push_str(text);
            }
        }
    }
    Ok(non_empty_delta(&combined))
}

fn parse_ollama_ndjson(provider: AiProviderKind, payload: &str) -> Result<StreamEvent, AiError> {
    let value = parse_json_value(provider, payload)?;
    check_embedded_error(provider, &value)?;
    let content = value
        .get("message")
        .and_then(|msg| msg.get("content"))
        .and_then(Value::as_str)
        .or_else(|| value.get("response").and_then(Value::as_str))
        .unwrap_or("");
    if !content.is_empty() {
        return Ok(StreamEvent::Delta(content.to_string()));
    }
    if value.get("done").and_then(Value::as_bool) == Some(true) {
        return Ok(StreamEvent::Done);
    }
    Ok(StreamEvent::Ignore)
}

fn check_embedded_error(provider: AiProviderKind, value: &Value) -> Result<(), AiError> {
    let Some(err_val) = value.get("error") else {
        return Ok(());
    };
    if err_val.is_null() {
        return Ok(());
    }
    let message = err_val
        .as_str()
        .map(str::to_owned)
        .or_else(|| {
            err_val
                .get("message")
                .and_then(Value::as_str)
                .map(str::to_owned)
        })
        .unwrap_or_else(|| err_val.to_string());
    Err(AiError::Protocol { provider, message })
}

fn parse_json_value(provider: AiProviderKind, payload: &str) -> Result<Value, AiError> {
    serde_json::from_str(payload).map_err(|err| AiError::Protocol {
        provider,
        message: format!("invalid JSON chunk: {err}"),
    })
}

fn non_empty_delta(text: &str) -> StreamEvent {
    if text.is_empty() {
        StreamEvent::Ignore
    } else {
        StreamEvent::Delta(text.to_string())
    }
}

fn strip_cr(slice: &[u8]) -> &[u8] {
    slice.strip_suffix(b"\r").unwrap_or(slice)
}

fn decode_utf8_line(provider: AiProviderKind, bytes: &[u8]) -> Result<String, AiError> {
    std::str::from_utf8(bytes)
        .map(str::to_owned)
        .map_err(|_| AiError::Protocol {
            provider,
            message: "stream contained invalid UTF-8 bytes".to_string(),
        })
}
