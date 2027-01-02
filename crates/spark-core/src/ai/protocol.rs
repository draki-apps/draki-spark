use serde_json::Value;

use super::config::AiProviderKind;
use super::error::{AiError, redact_secret};

pub(crate) const MAX_STREAM_LINE_BYTES: usize = 1024 * 1024;
pub(crate) const MAX_STREAM_TOTAL_BYTES: usize = 4 * 1024 * 1024;
pub(crate) const MAX_IGNORED_STREAM_LINES: usize = 16_384;
const UTF8_BOM: &[u8; 3] = b"\xEF\xBB\xBF";

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum StreamEvent {
    Ignore,
    Delta(String),
    Done,
}

/// Byte-accurate newline framer that preserves UTF-8 codepoints split across TCP chunks
/// while bounding per-line memory without rejecting valid multi-line chunks.
#[derive(Debug, Default)]
pub(crate) struct LineFramer {
    pending: Vec<u8>,
    saw_first_line: bool,
}

impl LineFramer {
    pub(crate) fn push_chunk(
        &mut self,
        provider: AiProviderKind,
        chunk: &[u8],
    ) -> Result<Vec<String>, AiError> {
        let mut lines = Vec::new();
        let mut rest = chunk;

        while let Some(nl_pos) = rest.iter().position(|&b| b == b'\n') {
            let segment = &rest[..nl_pos];
            rest = &rest[nl_pos + 1..];

            if self.pending.len().saturating_add(segment.len()) > MAX_STREAM_LINE_BYTES {
                self.pending.clear();
                return Err(line_too_long_error(provider));
            }

            let decoded = if self.pending.is_empty() {
                let raw = self.clean_line_bytes(segment);
                decode_utf8_line(provider, raw)?
            } else {
                self.pending.extend_from_slice(segment);
                let out = {
                    let raw = strip_cr(&self.pending);
                    let raw = if !self.saw_first_line {
                        raw.strip_prefix(UTF8_BOM).unwrap_or(raw)
                    } else {
                        raw
                    };
                    decode_utf8_line(provider, raw)?
                };
                self.saw_first_line = true;
                self.pending.clear();
                if self.pending.capacity() > 64 * 1024 {
                    self.pending.shrink_to(16 * 1024);
                }
                out
            };
            lines.push(decoded);
        }

        if !rest.is_empty() {
            if self.pending.len().saturating_add(rest.len()) > MAX_STREAM_LINE_BYTES {
                self.pending.clear();
                return Err(line_too_long_error(provider));
            }
            self.pending.extend_from_slice(rest);
        }

        Ok(lines)
    }

    pub(crate) fn finish(&mut self, provider: AiProviderKind) -> Result<Option<String>, AiError> {
        if self.pending.is_empty() {
            return Ok(None);
        }
        let raw = strip_cr(&self.pending);
        let raw = if !self.saw_first_line {
            raw.strip_prefix(UTF8_BOM).unwrap_or(raw)
        } else {
            raw
        };
        let decoded = decode_utf8_line(provider, raw)?;
        self.saw_first_line = true;
        self.pending.clear();
        Ok(Some(decoded))
    }

    fn clean_line_bytes<'a>(&mut self, segment: &'a [u8]) -> &'a [u8] {
        let trimmed = strip_cr(segment);
        if !self.saw_first_line {
            self.saw_first_line = true;
            trimmed.strip_prefix(UTF8_BOM).unwrap_or(trimmed)
        } else {
            trimmed
        }
    }
}

fn line_too_long_error(provider: AiProviderKind) -> AiError {
    AiError::Protocol {
        provider,
        message: format!("stream line exceeded {MAX_STREAM_LINE_BYTES} bytes"),
    }
}

pub(crate) fn parse_stream_line_redacted(
    provider: AiProviderKind,
    line: &str,
    api_key: Option<&str>,
) -> Result<StreamEvent, AiError> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return Ok(StreamEvent::Ignore);
    }
    let result = match provider {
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
    };
    result.map_err(|err| match err {
        AiError::Protocol { provider, message } => AiError::Protocol {
            provider,
            message: redact_secret(message, api_key),
        },
        other => other,
    })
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
