//! Decide what a decoded QR payload is allowed to do.

use spark_plugin_guest::ActionOutcome;

pub fn route_payload(payload: &str) -> ActionOutcome {
    let payload = payload.trim();
    if is_otpauth(payload) {
        return ActionOutcome {
            close_launcher: false,
            toast: Some("Detected 2FA QR — press Enter to add to TOTP Vault".into()),
            copy_text: None,
            open_url: None,
            replace_query: Some(format!("otp add {payload}")),
            refresh_results: false,
        };
    }
    if is_javascript(payload) {
        return ActionOutcome {
            close_launcher: true,
            toast: Some("QR copied without opening a script URL".into()),
            copy_text: Some(payload.to_owned()),
            open_url: None,
            replace_query: None,
            refresh_results: false,
        };
    }
    if is_safe_web_url(payload) {
        return ActionOutcome {
            close_launcher: true,
            toast: Some("Scanned & opened QR URL".into()),
            copy_text: Some(payload.to_owned()),
            open_url: Some(payload.to_owned()),
            replace_query: None,
            refresh_results: false,
        };
    }
    ActionOutcome {
        close_launcher: true,
        toast: Some("Scanned QR code copied".into()),
        copy_text: Some(payload.to_owned()),
        open_url: None,
        replace_query: None,
        refresh_results: false,
    }
}

pub fn is_otpauth(payload: &str) -> bool {
    payload
        .trim()
        .to_ascii_lowercase()
        .starts_with("otpauth://")
}

pub fn is_javascript(payload: &str) -> bool {
    payload
        .trim()
        .to_ascii_lowercase()
        .starts_with("javascript:")
}

pub fn is_safe_web_url(payload: &str) -> bool {
    let lowered = payload.to_ascii_lowercase();
    if !(lowered.starts_with("https://") || lowered.starts_with("http://")) {
        return false;
    }
    if payload
        .chars()
        .any(|ch| ch.is_control() || ch.is_whitespace())
    {
        return false;
    }
    url::Url::parse(payload)
        .ok()
        .is_some_and(|url| matches!(url.scheme(), "http" | "https") && url.host().is_some())
}
