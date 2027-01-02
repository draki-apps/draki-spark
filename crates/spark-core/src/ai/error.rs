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
        let message = redact_secret(message, None);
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

/// Scrubs explicit API keys, Authorization headers, query tokens, and provider-shaped
/// secret tokens from diagnostic, log, and HTTP/stream error messages.
pub(crate) fn redact_secret(mut text: String, api_key: Option<&str>) -> String {
    if let Some(secret) = api_key.map(str::trim).filter(|key| !key.is_empty()) {
        if text.contains(secret) {
            text = text.replace(secret, "[REDACTED]");
        }
        let encoded = percent_encode_secret(secret);
        if encoded != secret && text.contains(&encoded) {
            text = text.replace(&encoded, "[REDACTED]");
        }
    }
    text = scrub_scheme_tokens(&text, "bearer ");
    text = scrub_scheme_tokens(&text, "basic ");
    for header in [
        "x-api-key:",
        "x-goog-api-key:",
        "api-key:",
        "authorization:",
        "proxy-authorization:",
    ] {
        text = scrub_header_value(&text, header);
    }
    for param in ["api_key=", "access_token=", "x-goog-api-key=", "key="] {
        text = scrub_query_param(&text, param);
    }
    text = scrub_prefixed_tokens(&text, "sk-", 10);
    text = scrub_prefixed_tokens(&text, "AIza", 12);
    text
}

fn percent_encode_secret(secret: &str) -> String {
    let mut out = String::with_capacity(secret.len());
    for byte in secret.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

fn is_token_char(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.' | '+' | '/' | '=' | ':')
}

fn find_ascii_case_insensitive(haystack: &str, needle_lower: &str) -> Option<usize> {
    let h = haystack.as_bytes();
    let n = needle_lower.as_bytes();
    if n.is_empty() || h.len() < n.len() {
        return None;
    }
    (0..=h.len() - n.len()).find(|&idx| {
        haystack.is_char_boundary(idx)
            && haystack.is_char_boundary(idx + n.len())
            && h[idx..idx + n.len()].eq_ignore_ascii_case(n)
    })
}

fn scrub_scheme_tokens(input: &str, scheme_lower: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(pos) = find_ascii_case_insensitive(rest, scheme_lower) {
        let prefix_end = pos + scheme_lower.len();
        out.push_str(&rest[..prefix_end]);
        let after = rest[prefix_end..].trim_start_matches(' ');
        if let Some(stripped) = after.strip_prefix("[REDACTED]") {
            out.push_str("[REDACTED]");
            rest = stripped;
            continue;
        }
        let tok_len: usize = after
            .chars()
            .take_while(|&ch| is_token_char(ch))
            .map(char::len_utf8)
            .sum();
        if tok_len > 0 {
            out.push_str("[REDACTED]");
            rest = &after[tok_len..];
        } else {
            rest = after;
        }
    }
    out.push_str(rest);
    out
}

fn scrub_header_value(input: &str, header_lower: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(pos) = find_ascii_case_insensitive(rest, header_lower) {
        let prefix_end = pos + header_lower.len();
        out.push_str(&rest[..prefix_end]);
        let after = rest[prefix_end..].trim_start_matches(' ');
        if let Some(stripped) = after.strip_prefix("[REDACTED]") {
            out.push_str(" [REDACTED]");
            rest = stripped;
            continue;
        }
        let tok_len: usize = after
            .chars()
            .take_while(|&ch| is_token_char(ch))
            .map(char::len_utf8)
            .sum();
        if tok_len > 0 {
            out.push_str(" [REDACTED]");
            rest = &after[tok_len..];
        } else {
            rest = after;
        }
    }
    out.push_str(rest);
    out
}

fn scrub_query_param(input: &str, param_lower: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(pos) = find_ascii_case_insensitive(rest, param_lower) {
        let valid_boundary = pos == 0
            || rest[..pos]
                .chars()
                .next_back()
                .is_none_or(|prev| !prev.is_ascii_alphanumeric() && prev != '_');
        let prefix_end = pos + param_lower.len();
        out.push_str(&rest[..prefix_end]);
        let after = &rest[prefix_end..];
        if !valid_boundary || after.starts_with("[REDACTED]") {
            rest = after;
            continue;
        }
        let tok_len: usize = after
            .chars()
            .take_while(|&ch| !ch.is_whitespace() && !matches!(ch, '&' | '"' | '\'' | ')' | '>'))
            .map(char::len_utf8)
            .sum();
        if tok_len > 0 && (param_lower != "key=" || tok_len >= 8) {
            out.push_str("[REDACTED]");
            rest = &after[tok_len..];
        } else {
            rest = after;
        }
    }
    out.push_str(rest);
    out
}

fn scrub_prefixed_tokens(input: &str, prefix: &str, min_tail_chars: usize) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(pos) = rest.find(prefix) {
        out.push_str(&rest[..pos]);
        let after_prefix = &rest[pos + prefix.len()..];
        let mut tail_chars = 0usize;
        let mut tail_bytes = 0usize;
        for ch in after_prefix.chars() {
            if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' {
                tail_chars += 1;
                tail_bytes += ch.len_utf8();
            } else {
                break;
            }
        }
        if tail_chars >= min_tail_chars {
            out.push_str("[REDACTED]");
            rest = &after_prefix[tail_bytes..];
        } else {
            out.push_str(prefix);
            rest = after_prefix;
        }
    }
    out.push_str(rest);
    out
}
