use std::fmt;

use serde_json::{Value, json};
use url::Url;

use super::client::AiStreamRequest;
use super::config::{AiConfig, AiProviderKind};
use super::error::{AiError, redact_secret};
use super::url_guard::{resolve_endpoint_url, validate_base_url};

const MAX_ERROR_PREVIEW_CHARS: usize = 320;
const ANTHROPIC_API_VERSION: &str = "2023-06-01";
const OPENROUTER_REFERER: &str = "https://github.com/draki-apps/spark";
const OPENROUTER_TITLE: &str = "Draki Spark";

#[derive(Clone)]
pub(crate) struct PreparedAiRequest {
    pub(crate) endpoint: Url,
    pub(crate) accept: &'static str,
    pub(crate) headers: Vec<(&'static str, String)>,
    pub(crate) body: Value,
}

impl fmt::Debug for PreparedAiRequest {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let safe_headers: Vec<(&str, &str)> = self
            .headers
            .iter()
            .map(|(name, value)| {
                let shown = if is_secret_header_name(name) {
                    "[REDACTED]"
                } else {
                    value.as_str()
                };
                (*name, shown)
            })
            .collect();
        formatter
            .debug_struct("PreparedAiRequest")
            .field("endpoint", &self.endpoint.as_str())
            .field("accept", &self.accept)
            .field("headers", &safe_headers)
            .field("body", &self.body)
            .finish()
    }
}

fn is_secret_header_name(name: &str) -> bool {
    name.eq_ignore_ascii_case("authorization")
        || name.eq_ignore_ascii_case("proxy-authorization")
        || name.eq_ignore_ascii_case("x-api-key")
        || name.eq_ignore_ascii_case("x-goog-api-key")
        || name.eq_ignore_ascii_case("api-key")
}

pub(crate) fn prepare_request(
    config: &AiConfig,
    api_key: Option<&str>,
    request: AiStreamRequest<'_>,
) -> Result<PreparedAiRequest, AiError> {
    if request.prompt.trim().is_empty() {
        return Err(AiError::EmptyPrompt);
    }
    let provider = config.provider;
    let clean_key = api_key.map(str::trim).filter(|key| !key.is_empty());
    if provider.requires_api_key() && clean_key.is_none() {
        return Err(AiError::MissingApiKey { provider });
    }

    let base = validate_base_url(provider, config.effective_base_url())?;
    let endpoint = resolve_endpoint_url(provider, &base, config.effective_model())?;
    let body = build_request_body(config, request.prompt, request.system_prompt);
    let accept = match provider {
        AiProviderKind::Ollama => "application/x-ndjson",
        _ => "text/event-stream",
    };
    let headers = build_provider_headers(provider, clean_key);

    Ok(PreparedAiRequest {
        endpoint,
        accept,
        headers,
        body,
    })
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

    let redacted = redact_secret(candidate, api_key);
    redacted.chars().take(MAX_ERROR_PREVIEW_CHARS).collect()
}

fn build_provider_headers(
    provider: AiProviderKind,
    api_key: Option<&str>,
) -> Vec<(&'static str, String)> {
    let mut headers = Vec::with_capacity(3);
    match provider {
        AiProviderKind::OpenAi | AiProviderKind::OpenAiCompatible | AiProviderKind::Ollama => {
            if let Some(key) = api_key {
                headers.push(("authorization", format!("Bearer {key}")));
            }
        }
        AiProviderKind::OpenRouter => {
            if let Some(key) = api_key {
                headers.push(("authorization", format!("Bearer {key}")));
            }
            headers.push(("http-referer", OPENROUTER_REFERER.to_string()));
            headers.push(("x-title", OPENROUTER_TITLE.to_string()));
        }
        AiProviderKind::Anthropic => {
            if let Some(key) = api_key {
                headers.push(("x-api-key", key.to_string()));
            }
            headers.push(("anthropic-version", ANTHROPIC_API_VERSION.to_string()));
        }
        AiProviderKind::Gemini => {
            if let Some(key) = api_key {
                headers.push(("x-goog-api-key", key.to_string()));
            }
        }
    }
    headers
}
