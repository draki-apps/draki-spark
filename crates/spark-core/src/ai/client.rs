use std::time::{Duration, Instant};

use tokio_util::sync::CancellationToken;

use super::config::{AiConfig, AiProviderKind};
use super::error::{AiError, redact_secret};
use super::protocol::{
    LineFramer, MAX_IGNORED_STREAM_LINES, MAX_STREAM_TOTAL_BYTES, StreamEvent,
    parse_stream_line_redacted,
};
use super::request::extract_http_error_message;
pub(crate) use super::request::prepare_request;
use super::url_guard::{resolve_endpoint_url, validate_base_url};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const DEFAULT_STREAM_IDLE_TIMEOUT: Duration = Duration::from_secs(90);
const MAX_ERROR_BODY_BYTES: usize = 16 * 1024;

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

/// Reusable async streaming client for OpenAI, Anthropic, Gemini, OpenRouter,
/// Ollama, and OpenAI-compatible endpoints.
#[derive(Clone)]
pub struct AiClient {
    http: reqwest::Client,
    idle_timeout: Duration,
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
        Ok(Self {
            http,
            idle_timeout: DEFAULT_STREAM_IDLE_TIMEOUT,
        })
    }

    #[cfg(test)]
    pub(crate) fn with_idle_timeout(mut self, idle_timeout: Duration) -> Self {
        self.idle_timeout = idle_timeout;
        self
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

        let mut response =
            tokio::time::timeout(self.idle_timeout, builder.json(&prepared.body).send())
                .await
                .map_err(|_| idle_timeout_err(provider, self.idle_timeout))?
                .map_err(|err| map_transport_err(provider, &err, clean_key))?;

        let status = response.status();
        if !status.is_success() {
            let err_bytes =
                read_bounded_body(&mut response, provider, clean_key, self.idle_timeout).await?;
            let message = extract_http_error_message(status.as_u16(), &err_bytes, clean_key);
            return Err(AiError::from_http_status(
                provider,
                status.as_u16(),
                message,
            ));
        }

        let mut framer = LineFramer::default();
        let mut accumulated = String::new();
        let mut ignored_streak = 0usize;
        while let Some(chunk) = tokio::time::timeout(self.idle_timeout, response.chunk())
            .await
            .map_err(|_| idle_timeout_err(provider, self.idle_timeout))?
            .map_err(|err| map_transport_err(provider, &err, clean_key))?
        {
            if consume_chunk_bounded(
                provider,
                &mut framer,
                &chunk,
                &mut accumulated,
                &mut ignored_streak,
                clean_key,
                &mut on_delta,
            )? {
                return Ok(accumulated);
            }
        }
        if let Some(trailing) = framer.finish(provider)? {
            let _ = apply_line_bounded(
                provider,
                &trailing,
                &mut accumulated,
                &mut ignored_streak,
                clean_key,
                &mut on_delta,
            )?;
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

#[cfg(test)]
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
    let mut ignored_streak = 0usize;
    consume_chunk_bounded(
        provider,
        framer,
        chunk,
        accumulated,
        &mut ignored_streak,
        None,
        on_delta,
    )
}

pub(crate) fn consume_chunk_bounded<F>(
    provider: AiProviderKind,
    framer: &mut LineFramer,
    chunk: &[u8],
    accumulated: &mut String,
    ignored_streak: &mut usize,
    api_key: Option<&str>,
    on_delta: &mut F,
) -> Result<bool, AiError>
where
    F: FnMut(&str),
{
    for line in framer.push_chunk(provider, chunk)? {
        if apply_line_bounded(
            provider,
            &line,
            accumulated,
            ignored_streak,
            api_key,
            on_delta,
        )? {
            return Ok(true);
        }
    }
    Ok(false)
}

fn apply_line_bounded<F>(
    provider: AiProviderKind,
    line: &str,
    accumulated: &mut String,
    ignored_streak: &mut usize,
    api_key: Option<&str>,
    on_delta: &mut F,
) -> Result<bool, AiError>
where
    F: FnMut(&str),
{
    match parse_stream_line_redacted(provider, line, api_key)? {
        StreamEvent::Ignore => {
            *ignored_streak = ignored_streak.saturating_add(1);
            if *ignored_streak > MAX_IGNORED_STREAM_LINES {
                return Err(AiError::Protocol {
                    provider,
                    message: format!(
                        "stream exceeded {MAX_IGNORED_STREAM_LINES} consecutive empty/keepalive frames"
                    ),
                });
            }
            Ok(false)
        }
        StreamEvent::Delta(delta) => {
            *ignored_streak = 0;
            if accumulated.len().saturating_add(delta.len()) > MAX_STREAM_TOTAL_BYTES {
                return Err(AiError::Protocol {
                    provider,
                    message: format!("stream response exceeded {MAX_STREAM_TOTAL_BYTES} bytes"),
                });
            }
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
    idle_timeout: Duration,
) -> Result<Vec<u8>, AiError> {
    let mut out = Vec::new();
    while let Some(chunk) = tokio::time::timeout(idle_timeout, response.chunk())
        .await
        .map_err(|_| idle_timeout_err(provider, idle_timeout))?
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

fn idle_timeout_err(provider: AiProviderKind, timeout: Duration) -> AiError {
    AiError::Transport {
        provider,
        message: format!(
            "stream timed out after {} ms without data",
            timeout.as_millis()
        ),
    }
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
