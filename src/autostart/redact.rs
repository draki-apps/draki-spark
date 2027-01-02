//! Filesystem path redaction and cross-OS diagnostic normalization for autostart errors.

use std::path::Path;

use draki_plugin_autostart::AutostartError;

/// Converts an [`AutostartError`] into a clear UI message with zero absolute-path leaks.
pub fn sanitize_autostart_error(err: &AutostartError, configured_path: Option<&Path>) -> String {
    match err {
        AutostartError::InvalidAppName { reason } => {
            format!(
                "invalid application identifier ({})",
                sanitize_autostart_error_text(reason, configured_path)
            )
        }
        AutostartError::InvalidExecutablePath { reason, .. } => {
            sanitize_autostart_error_text(reason, configured_path)
        }
        AutostartError::InvalidArg { reason } => {
            format!(
                "invalid launch argument ({})",
                sanitize_autostart_error_text(reason, configured_path)
            )
        }
        AutostartError::BackendFailed { operation, message } => {
            let cleaned = sanitize_autostart_error_text(message, configured_path);
            if cleaned.starts_with("application executable")
                || cleaned.starts_with("Spark is running from")
                || cleaned.starts_with("macOS Login Items")
            {
                cleaned
            } else {
                format!("{operation} failed: {cleaned}")
            }
        }
    }
}

/// Redacts filesystem paths (including configured app path, home directory, quoted paths,
/// Windows drive/UNC/verbatim paths, and key=path/key:path tokens) from raw error strings.
pub fn sanitize_autostart_error_text(raw: &str, configured_path: Option<&Path>) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return "unknown autostart error".to_string();
    }
    if let Some(mapped) = classify_known_os_autostart_error(trimmed) {
        return mapped;
    }

    let mut sanitized = trimmed.to_string();
    if let Some(path) = configured_path {
        let lossy = path.to_string_lossy();
        if lossy.len() > 1 {
            sanitized = sanitized.replace(lossy.as_ref(), "<app>");
        }
    }
    if let Some(home) = dirs::home_dir() {
        let home_str = home.to_string_lossy();
        if home_str.len() > 1 {
            sanitized = sanitized.replace(home_str.as_ref(), "<path>");
        }
    }
    redact_quoted_and_token_paths(&sanitized)
}

fn classify_known_os_autostart_error(trimmed: &str) -> Option<String> {
    let lower = trimmed.to_ascii_lowercase();
    if lower.contains("app path doesn't exist") || lower.contains("executable path does not exist")
    {
        return Some(
            "application executable was not found (run Spark from an installed app bundle)"
                .to_string(),
        );
    }
    if lower.contains("app path is not absolute")
        || lower.contains("executable path must be absolute")
    {
        return Some("application executable path must be absolute".to_string());
    }
    if lower.contains("temporary gatekeeper translocation path") {
        return Some(
            "Spark is running from a temporary Gatekeeper translocation path (move Spark.app to /Applications first)"
                .to_string(),
        );
    }
    if lower.contains("mounted disk image") {
        return Some(
            "Spark is running from a mounted disk image (move Spark.app to /Applications first)"
                .to_string(),
        );
    }
    if lower.contains("smappservice") {
        return Some(format_smappservice_error(&lower));
    }
    if lower.contains("failed to execute apple script") {
        return Some(
            "macOS Login Items automation was denied in System Settings → Privacy & Security → Automation"
                .to_string(),
        );
    }
    None
}

fn format_smappservice_error(lower: &str) -> String {
    let code = lower
        .rsplit_once(':')
        .map(|(_, rhs)| rhs.trim().trim_end_matches('.'))
        .unwrap_or("");
    // `kSMErrorLaunchDeniedByUser` (1) or BTM background-item rejection vs code-signature errors.
    match code {
        "1" => "macOS Login Items permission is disabled for Spark in System Settings → General → Login Items".to_string(),
        "3" | "-67062" => "macOS Login Items requires a signed Spark.app bundle installed in /Applications".to_string(),
        other if !other.is_empty() && other.chars().all(|c| c.is_ascii_digit() || c == '-') => {
            format!(
                "macOS Login Items registration failed (SMAppService status {other}); check System Settings → General → Login Items"
            )
        }
        _ => "macOS Login Items registration failed; check System Settings → General → Login Items"
            .to_string(),
    }
}

fn redact_quoted_and_token_paths(input: &str) -> String {
    let mut text = redact_symmetric_delimited(input, '`');
    text = redact_symmetric_delimited(&text, '"');
    text = redact_symmetric_delimited(&text, '\'');
    text = redact_paired_delimited(&text, '(', ')');
    text = redact_paired_delimited(&text, '[', ']');
    text.split_whitespace()
        .map(redact_path_token)
        .collect::<Vec<_>>()
        .join(" ")
}

fn redact_symmetric_delimited(input: &str, quote: char) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(start) = rest.find(quote) {
        out.push_str(&rest[..start]);
        let after_open = &rest[start + quote.len_utf8()..];
        let Some(end) = after_open.find(quote) else {
            out.push_str(&rest[start..]);
            return out;
        };
        let inner = &after_open[..end];
        out.push(quote);
        if looks_like_path(inner) {
            out.push_str("<path>");
        } else {
            out.push_str(inner);
        }
        out.push(quote);
        rest = &after_open[end + quote.len_utf8()..];
    }
    out.push_str(rest);
    out
}

fn redact_paired_delimited(input: &str, open: char, close: char) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(start) = rest.find(open) {
        out.push_str(&rest[..start]);
        let after_open = &rest[start + open.len_utf8()..];
        let Some(end) = after_open.find(close) else {
            out.push_str(&rest[start..]);
            return out;
        };
        let inner = &after_open[..end];
        out.push(open);
        if !inner.contains(open) && looks_like_path(inner.trim()) {
            out.push_str("<path>");
        } else {
            out.push_str(inner);
        }
        out.push(close);
        rest = &after_open[end + close.len_utf8()..];
    }
    out.push_str(rest);
    out
}

fn trim_punct(s: &str) -> &str {
    s.trim_matches(|ch: char| matches!(ch, '\'' | '"' | '`' | '(' | ')' | '[' | ']' | ',' | ';'))
}

fn redact_path_token(token: &str) -> String {
    let trimmed = trim_punct(token);
    if looks_like_path(trimmed) {
        return token.replacen(trimmed, "<path>", 1);
    }
    if let Some(after_scheme) = trimmed.strip_prefix("file://") {
        let candidate = trim_punct(after_scheme);
        if looks_like_path(candidate) {
            return token.replacen(candidate, "<path>", 1);
        }
    }
    for sep in ['=', ':'] {
        if let Some((lhs, rhs)) = trimmed.split_once(sep)
            && !lhs.is_empty()
            && !lhs.eq_ignore_ascii_case("file")
        {
            let rhs_clean = trim_punct(rhs);
            if looks_like_path(rhs_clean) {
                return token.replacen(rhs_clean, "<path>", 1);
            }
        }
    }
    token.to_string()
}

pub(crate) fn looks_like_path(candidate: &str) -> bool {
    if let Some(rest) = candidate
        .strip_prefix("~/")
        .or_else(|| candidate.strip_prefix("~\\"))
    {
        return !rest.is_empty();
    }
    if let Some(rest) = candidate.strip_prefix('/') {
        return rest
            .chars()
            .next()
            .is_some_and(|ch| ch.is_alphanumeric() || matches!(ch, '.' | '_' | '-'));
    }
    if let Some(rest) = candidate
        .strip_prefix(r"\\?\")
        .or_else(|| candidate.strip_prefix(r"\\.\"))
    {
        return !rest.is_empty();
    }
    if let Some(rest) = candidate.strip_prefix(r"\\") {
        return rest.contains('\\');
    }
    let bytes = candidate.as_bytes();
    bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && matches!(bytes[2], b'\\' | b'/')
}
