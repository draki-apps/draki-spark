//! Decide what a decoded QR payload is allowed to do.
//!
//! Only validated `http`, `https`, and `mailto` URLs may trigger `open_url`.
//! Every other payload (other URI schemes, scripts, CJK/plain text) copies safely.

use spark_plugin_guest::ActionOutcome;

use super::decode::sanitize_decoded_text;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpenableScheme {
    Http,
    Https,
    Mailto,
}

pub fn route_payload(raw_payload: &str) -> ActionOutcome {
    let payload = sanitize_decoded_text(raw_payload);
    if payload.is_empty() {
        return ActionOutcome {
            close_launcher: false,
            toast: Some("QR code payload was empty".into()),
            copy_text: None,
            open_url: None,
            replace_query: None,
            refresh_results: false,
        };
    }
    if is_otpauth(&payload) {
        return ActionOutcome {
            close_launcher: false,
            toast: Some("Detected 2FA QR — press Enter to add to TOTP Vault".into()),
            copy_text: None,
            open_url: None,
            replace_query: Some(format!("otp add {payload}")),
            refresh_results: false,
        };
    }
    if is_script_scheme(&payload) {
        return ActionOutcome {
            close_launcher: true,
            toast: Some("QR copied without opening a script URL".into()),
            copy_text: Some(payload),
            open_url: None,
            replace_query: None,
            refresh_results: false,
        };
    }
    if let Some(scheme) = classify_openable_url(&payload) {
        let toast = match scheme {
            OpenableScheme::Mailto => "Scanned & opened mailto QR link",
            OpenableScheme::Http | OpenableScheme::Https => "Scanned & opened QR URL",
        };
        return ActionOutcome {
            close_launcher: true,
            toast: Some(toast.into()),
            copy_text: Some(payload.clone()),
            open_url: Some(payload),
            replace_query: None,
            refresh_results: false,
        };
    }
    if has_custom_uri_scheme(&payload) {
        return ActionOutcome {
            close_launcher: true,
            toast: Some("QR copied (only http, https, and mailto URLs open automatically)".into()),
            copy_text: Some(payload),
            open_url: None,
            replace_query: None,
            refresh_results: false,
        };
    }
    ActionOutcome {
        close_launcher: true,
        toast: Some("Scanned QR code copied".into()),
        copy_text: Some(payload),
        open_url: None,
        replace_query: None,
        refresh_results: false,
    }
}

pub fn is_otpauth(payload: &str) -> bool {
    let trimmed = payload.trim();
    starts_with_ascii_ci(trimmed, "otpauth://")
        && !trimmed
            .chars()
            .any(|ch| ch.is_control() || ch.is_whitespace())
}

pub fn is_javascript(payload: &str) -> bool {
    starts_with_ascii_ci(payload.trim(), "javascript:")
}

fn is_script_scheme(payload: &str) -> bool {
    let trimmed = payload.trim();
    starts_with_ascii_ci(trimmed, "javascript:")
        || starts_with_ascii_ci(trimmed, "vbscript:")
        || starts_with_ascii_ci(trimmed, "data:")
}

fn starts_with_ascii_ci(text: &str, prefix: &str) -> bool {
    text.get(..prefix.len())
        .is_some_and(|head| head.eq_ignore_ascii_case(prefix))
}

pub fn classify_openable_url(payload: &str) -> Option<OpenableScheme> {
    if payload.is_empty()
        || payload
            .chars()
            .any(|ch| ch.is_control() || ch.is_whitespace())
    {
        return None;
    }
    let parsed = url::Url::parse(payload).ok()?;
    match parsed.scheme() {
        "http" => parsed.host().map(|_| OpenableScheme::Http),
        "https" => parsed.host().map(|_| OpenableScheme::Https),
        "mailto" => is_valid_mailto(&parsed).then_some(OpenableScheme::Mailto),
        _ => None,
    }
}

fn is_valid_mailto(parsed: &url::Url) -> bool {
    if parsed.host().is_some() || !parsed.username().is_empty() || parsed.password().is_some() {
        return false;
    }
    let recipient = parsed.path().trim();
    let Some((local, domain)) = recipient.split_once('@') else {
        return false;
    };
    !local.is_empty()
        && !domain.is_empty()
        && domain.contains('.')
        && !domain.starts_with('.')
        && !domain.ends_with('.')
        && !recipient.contains(['/', '\\'])
        && recipient.matches('@').count() == 1
}

fn has_custom_uri_scheme(payload: &str) -> bool {
    let Some((scheme, rest)) = payload.split_once(':') else {
        return false;
    };
    if scheme.is_empty() || rest.is_empty() {
        return false;
    }
    let mut chars = scheme.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    first.is_ascii_alphabetic()
        && chars.all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '+' | '-' | '.'))
        && !payload.contains(char::is_whitespace)
}
