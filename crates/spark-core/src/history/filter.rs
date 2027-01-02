//! Privacy, noise, and normalization rules for Spark query history.

/// Default minimum trimmed character count for recording a query.
pub const DEFAULT_MIN_CHARS: usize = 2;

/// Default maximum trimmed character count for recording a query.
pub const DEFAULT_MAX_CHARS: usize = 512;

/// Default maximum number of persisted history rows.
pub const DEFAULT_MAX_ENTRIES: usize = 1000;

/// Built-in trigger keywords whose queries are never recorded to history.
pub const DEFAULT_SENSITIVE_TRIGGERS: &[&str] = &[
    "bw",
    "bitwarden",
    "pass",
    "password",
    "1p",
    "1password",
    "op",
    "otp",
    "totp",
    "2fa",
    "secret",
    "secrets",
    "vault",
    "keychain",
];

const SECRET_PREFIXES: &[&str] = &[
    "sk-",
    "sk_live_",
    "sk_test_",
    "rk_live_",
    "rk_test_",
    "ghp_",
    "gho_",
    "ghu_",
    "ghs_",
    "ghr_",
    "github_pat_",
    "glpat-",
    "xoxb-",
    "xoxp-",
    "xoxa-",
    "xoxs-",
    "akia",
    "asia",
    "aiza",
    "ya29.",
    "hf_",
];

/// Normalizes a query for deduplication and case-insensitive matching.
pub fn normalize_query(query: &str) -> String {
    query.trim().to_lowercase()
}

/// Normalizes an optional trigger tag for persistence and filtering.
pub fn normalize_trigger_kind(trigger_kind: Option<&str>) -> Option<String> {
    let raw = trigger_kind?.trim();
    if raw.is_empty() {
        None
    } else {
        Some(raw.to_lowercase())
    }
}

/// Returns `true` when `query` and `trigger_kind` are safe and useful to persist.
///
/// Rejects empty/whitespace strings, queries shorter than [`DEFAULT_MIN_CHARS`] or
/// longer than [`DEFAULT_MAX_CHARS`] characters, sensitive secret triggers, and
/// token/key/PEM/JWT-like payloads.
pub fn should_record(query: &str, trigger_kind: Option<&str>) -> bool {
    let trimmed = query.trim();
    let char_len = trimmed.chars().count();
    if !(DEFAULT_MIN_CHARS..=DEFAULT_MAX_CHARS).contains(&char_len) {
        return false;
    }
    if trimmed.contains('\0') {
        return false;
    }
    if let Some(trigger) = trigger_kind
        && is_sensitive_trigger(trigger)
    {
        return false;
    }
    if let Some(first_token) = trimmed.split_whitespace().next()
        && is_sensitive_trigger(first_token)
    {
        return false;
    }
    !looks_like_secret(trimmed)
}

/// Returns `true` if `trigger` matches a built-in sensitive credential/secret trigger.
pub fn is_sensitive_trigger(trigger: &str) -> bool {
    let norm = trigger.trim().trim_end_matches(':').to_lowercase();
    if norm.is_empty() {
        return false;
    }
    DEFAULT_SENSITIVE_TRIGGERS
        .iter()
        .any(|candidate| *candidate == norm)
}

/// Heuristic check for Bearer tokens, JWTs, API keys, and PEM private key blocks.
pub fn looks_like_secret(query: &str) -> bool {
    let lower = query.to_lowercase();
    if lower.contains("-----begin ") && lower.contains("private key") {
        return true;
    }
    if lower.contains("bearer ") {
        let after = lower.split("bearer ").nth(1).unwrap_or("").trim();
        if after.len() >= 12 {
            return true;
        }
    }
    if lower.contains("password=") || lower.contains("passwd=") || lower.contains("api_key=") {
        return true;
    }
    for token in query.split(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | ',' | ';')) {
        if token.is_empty() {
            continue;
        }
        if is_secret_token(token) {
            return true;
        }
    }
    false
}

fn is_secret_token(token: &str) -> bool {
    let lower = token.to_lowercase();
    if SECRET_PREFIXES
        .iter()
        .any(|prefix| lower.starts_with(prefix) && token.len() >= prefix.len() + 8)
    {
        return true;
    }
    // Check prefix after `=` (e.g. `OPENAI_API_KEY=sk-...`).
    if let Some((_, value)) = token.split_once('=')
        && is_secret_token(value)
    {
        return true;
    }
    looks_like_jwt(token)
}

fn looks_like_jwt(token: &str) -> bool {
    let mut parts = token.split('.');
    let (Some(header), Some(payload), Some(sig), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return false;
    };
    header.len() >= 8
        && payload.len() >= 8
        && sig.len() >= 8
        && header.starts_with("eyJ")
        && [header, payload, sig].iter().all(|part| {
            part.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'=')
        })
}
