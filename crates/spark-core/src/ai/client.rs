use std::time::{Duration, Instant};

use serde_json::Value;
use tokio_util::sync::CancellationToken;
use url::Url;

use super::config::{AiConfig, AiProviderKind};
use super::error::{AiError, redact_secret};
use super::protocol::{
    LineFramer, StreamEvent, build_request_body, extract_http_error_message, parse_stream_line,
};
use super::url_guard::{resolve_endpoint_url, validate_base_url};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_ERROR_BODY_BYTES: usize = 16 * 1024;
const ANTHROPIC_API_VERSION: &str = "2023-06-01";
const OPENROUTER_REFERER: &str = "https://github.com/draki-apps/spark";
const OPENROUTER_TITLE: &str = "Draki Spark";

/// Prompt payload passed to [`AiClient::stream`].
#[derive(Debug, Clone, Copy)]
pub struct AiStreamRequest<'a> {
    pub prompt: &'a str,
    pub system_prompt: Option<&'a str>,
}

impl<'a> AiStreamRequest<'a> {
    pub const fn new(prompt: &'a str, system_prompt: Option<&'a str>) -> Self {
        Self {
            prompt,
            system_prompt,
        }
    }
}

/// Summary returned by [`AiClient::test_connection`] / [`test_ai_connection`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AiConnectionReport {
    pub provider: AiProviderKind,
    pub model: String,
    pub endpoint: String,
    pub latency_ms: u64,
    pub sample_response: String,
}

#[derive(Debug, Clone)]
pub(crate) struct PreparedAiRequest {
    pub(crate) endpoint: Url,
    pub(crate) accept: &'static str,
    pub(crate) headers: Vec<(&'static str, String)>,
    pub(crate) body: Value,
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

/// Reusable async streaming client for OpenAI, Anthropic, Gemini, OpenRouter,
/// Ollama, and OpenAI-compatible endpoints.
#[derive(Clone)]
pub struct AiClient {
    http: reqwest::Client,
}

impl AiClient {
    pub fn new() -> Result<Self, AiError> {
        let http = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(CONNECT_TIMEOUT)
            .no_proxy()
            .user_agent("draki-spark-ai/0.3")
            .build()
            .map_err(|err| AiError::Transport {
                provider: AiProviderKind::OpenAi,
                message: format!("failed to construct HTTP client: {err}"),
            })?;
        Ok(Self { http })
    }

    /// Streams tokens from `config.provider`, invoking `on_delta` on each non-empty delta.
    pub async fn stream<F>(
        &self,
        config: &AiConfig,
        api_key: Option<&str>,
        request: AiStreamRequest<'_>,
        on_delta: F,
        cancel_token: CancellationToken,
    ) -> Result<String, AiError>
    where
        F: FnMut(&str) + Send,
    {
        if cancel_token.is_cancelled() {
            return Err(AiError::Cancelled);
        }
        tokio::select! {
            biased;
            () = cancel_token.cancelled() => Err(AiError::Cancelled),
            outcome = self.stream_pure(config, api_key, request, on_delta) => outcome,
        }
    }

    /// Verifies endpoint reachability, authentication, and streaming response framing.
    pub async fn test_connection(
        &self,
        config: &AiConfig,
        api_key: Option<&str>,
        cancel_token: CancellationToken,
    ) -> Result<AiConnectionReport, AiError> {
        let mut probe_config = config.clone();
        probe_config.max_tokens = 16;
        probe_config.temperature = 0.0;

        let base = validate_base_url(probe_config.provider, probe_config.effective_base_url())?;
        let endpoint =
            resolve_endpoint_url(probe_config.provider, &base, probe_config.effective_model())?;

        let started = Instant::now();
        let sample = self
            .stream(
                &probe_config,
                api_key,
                AiStreamRequest::new("Reply with OK.", Some("Reply with OK only.")),
                |_| {},
                cancel_token,
            )
            .await?;

        Ok(AiConnectionReport {
            provider: probe_config.provider,
            model: probe_config.effective_model().to_string(),
            endpoint: endpoint.to_string(),
            latency_ms: u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
            sample_response: sample.trim().to_string(),
        })
    }

    async fn stream_pure<F>(
        &self,
        config: &AiConfig,
        api_key: Option<&str>,
        request: AiStreamRequest<'_>,
        mut on_delta: F,
    ) -> Result<String, AiError>
    where
        F: FnMut(&str) + Send,
    {
        let provider = config.provider;
        let clean_key = api_key.map(str::trim).filter(|key| !key.is_empty());
        let prepared = prepare_request(config, clean_key, request)?;

        let mut builder = self
            .http
            .post(prepared.endpoint)
            .header(reqwest::header::CONTENT_TYPE, "application/json")
            .header(reqwest::header::ACCEPT, prepared.accept);

        for (name, value) in &prepared.headers {
            builder = builder.header(*name, value);
        }

        let mut response = builder
            .json(&prepared.body)
            .send()
            .await
            .map_err(|err| map_transport_err(provider, &err, clean_key))?;

        let status = response.status();
        if !status.is_success() {
            let err_bytes = read_bounded_body(&mut response, provider, clean_key).await?;
            let message = extract_http_error_message(status.as_u16(), &err_bytes, clean_key);
            return Err(AiError::from_http_status(
                provider,
                status.as_u16(),
                message,
            ));
        }

        let mut framer = LineFramer::default();
        let mut accumulated = String::new();
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|err| map_transport_err(provider, &err, clean_key))?
        {
            if consume_chunk(
                provider,
                &mut framer,
                &chunk,
                &mut accumulated,
                &mut on_delta,
            )? {
                return Ok(accumulated);
            }
        }
        if let Some(trailing) = framer.finish(provider)? {
            let _ = apply_line(provider, &trailing, &mut accumulated, &mut on_delta)?;
        }
        Ok(accumulated)
    }
}

/// Streams a Quick AI completion across OpenAI, Anthropic, Gemini, OpenRouter,
/// Ollama, or OpenAI-compatible SSE/NDJSON endpoints.
#[allow(clippy::too_many_arguments)]
pub async fn stream_completion<F>(
    config: &AiConfig,
    api_key: Option<&str>,
    prompt: &str,
    system_prompt: Option<&str>,
    on_delta: F,
    cancel_token: CancellationToken,
) -> Result<String, AiError>
where
    F: FnMut(&str) + Send,
{
    let client = AiClient::new()?;
    client
        .stream(
            config,
            api_key,
            AiStreamRequest::new(prompt, system_prompt),
            on_delta,
            cancel_token,
        )
        .await
}

/// Runs a lightweight streaming connection check against the configured AI provider.
pub async fn test_ai_connection(
    config: &AiConfig,
    api_key: Option<&str>,
    cancel_token: CancellationToken,
) -> Result<AiConnectionReport, AiError> {
    let client = AiClient::new()?;
    client.test_connection(config, api_key, cancel_token).await
}

pub(crate) fn consume_chunk<F>(
    provider: AiProviderKind,
    framer: &mut LineFramer,
    chunk: &[u8],
    accumulated: &mut String,
    on_delta: &mut F,
) -> Result<bool, AiError>
where
    F: FnMut(&str),
{
    for line in framer.push_chunk(provider, chunk)? {
        if apply_line(provider, &line, accumulated, on_delta)? {
            return Ok(true);
        }
    }
    Ok(false)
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

fn apply_line<F>(
    provider: AiProviderKind,
    line: &str,
    accumulated: &mut String,
    on_delta: &mut F,
) -> Result<bool, AiError>
where
    F: FnMut(&str),
{
    match parse_stream_line(provider, line)? {
        StreamEvent::Ignore => Ok(false),
        StreamEvent::Delta(delta) => {
            accumulated.push_str(&delta);
            on_delta(&delta);
            Ok(false)
        }
        StreamEvent::Done => Ok(true),
    }
}

async fn read_bounded_body(
    response: &mut reqwest::Response,
    provider: AiProviderKind,
    api_key: Option<&str>,
) -> Result<Vec<u8>, AiError> {
    let mut out = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|err| map_transport_err(provider, &err, api_key))?
    {
        let remaining = MAX_ERROR_BODY_BYTES.saturating_sub(out.len());
        if remaining == 0 {
            break;
        }
        let take = remaining.min(chunk.len());
        out.extend_from_slice(&chunk[..take]);
        if out.len() >= MAX_ERROR_BODY_BYTES {
            break;
        }
    }
    Ok(out)
}

fn map_transport_err(
    provider: AiProviderKind,
    err: &reqwest::Error,
    api_key: Option<&str>,
) -> AiError {
    AiError::Transport {
        provider,
        message: redact_secret(err.to_string(), api_key),
    }
}
