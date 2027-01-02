use thiserror::Error;

use super::config::AiProviderKind;

/// Typed failures surfaced by the Quick AI streaming client and URL validator.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum AiError {
    #[error("{provider} requires an API key in Keychain (dev.draki.spark.ai:{slot})", slot = provider.as_str())]
    MissingApiKey { provider: AiProviderKind },

    #[error("AI prompt is empty; type a query or select text first")]
    EmptyPrompt,

    #[error("invalid AI model configuration: {reason}")]
    InvalidModel { reason: String },

    #[error("unsafe AI endpoint URL: {reason}")]
    UnsafeUrl { reason: String },

    #[error("{provider} authentication failed (HTTP {status}): {message}")]
    Unauthorized {
        provider: AiProviderKind,
        status: u16,
        message: String,
    },

    #[error("{provider} rate limit exceeded (HTTP 429): {message}")]
    RateLimited {
        provider: AiProviderKind,
        message: String,
    },

    #[error("{provider} server error (HTTP {status}): {message}")]
    ServerError {
        provider: AiProviderKind,
        status: u16,
        message: String,
    },

    #[error("{provider} request failed (HTTP {status}): {message}")]
    HttpStatus {
        provider: AiProviderKind,
        status: u16,
        message: String,
    },

    #[error("{provider} network error: {message}")]
    Transport {
        provider: AiProviderKind,
        message: String,
    },

    #[error("{provider} stream protocol error: {message}")]
    Protocol {
        provider: AiProviderKind,
        message: String,
    },

    #[error("AI streaming request was cancelled")]
    Cancelled,
}

impl AiError {
    pub const fn is_cancelled(&self) -> bool {
        matches!(self, Self::Cancelled)
    }

    pub const fn is_auth_error(&self) -> bool {
        matches!(self, Self::MissingApiKey { .. } | Self::Unauthorized { .. })
    }

    pub const fn is_rate_limited(&self) -> bool {
        matches!(self, Self::RateLimited { .. })
    }

    pub(crate) fn from_http_status(provider: AiProviderKind, status: u16, message: String) -> Self {
        match status {
            401 | 403 => Self::Unauthorized {
                provider,
                status,
                message,
            },
            429 => Self::RateLimited { provider, message },
            500..=599 => Self::ServerError {
                provider,
                status,
                message,
            },
            _ => Self::HttpStatus {
                provider,
                status,
                message,
            },
        }
    }
}

pub(crate) fn redact_secret(mut text: String, api_key: Option<&str>) -> String {
    if let Some(secret) = api_key.map(str::trim).filter(|key| !key.is_empty())
        && text.contains(secret)
    {
        text = text.replace(secret, "[REDACTED]");
    }
    text
}
