use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use url::{Host, Url};

use super::config::{AiProviderKind, validate_model_name};
use super::error::AiError;

const BLOCKED_METADATA_HOSTS: &[&str] = &[
    "metadata",
    "metadata.goog",
    "metadata.google.internal",
    "instance-data",
    "instance-data.ec2.internal",
];

/// Validates a provider base URL against Spark's HTTPS and SSRF rules.
///
/// Remote providers (`OpenAi`, `Anthropic`, `Gemini`, `OpenRouter`) strictly
/// require `https://`. `Ollama` and `OpenAiCompatible` also permit `http://`
/// exclusively on loopback hosts (`localhost`, `127.0.0.1`, `[::1]`). Cloud
/// metadata and link-local addresses (`169.254.0.0/16`, `fe80::/10`,
/// `100.100.100.200`, `fd00:ec2::254`, `0.0.0.0`, `::`) are always rejected.
pub fn validate_base_url(provider: AiProviderKind, raw_url: &str) -> Result<Url, AiError> {
    let trimmed = raw_url.trim();
    if trimmed.is_empty() {
        return Err(unsafe_url("base URL is empty"));
    }
    if trimmed.len() > 2048 {
        return Err(unsafe_url("base URL exceeds 2048 characters"));
    }
    if trimmed.chars().any(|ch| ch.is_control() || ch == '\\') {
        return Err(unsafe_url("base URL contains illegal characters"));
    }
    if raw_url_has_dot_segment(trimmed) {
        return Err(unsafe_url(
            "base URL must not contain '.' or '..' path segments",
        ));
    }

    let url = Url::parse(trimmed).map_err(|err| unsafe_url(format!("invalid URL: {err}")))?;
    let scheme = url.scheme();
    if scheme != "https" && scheme != "http" {
        return Err(unsafe_url(format!(
            "scheme `{scheme}` is not permitted; use https:// (or http://localhost for local Ollama)"
        )));
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err(unsafe_url(
            "credentials must never be embedded in the base URL",
        ));
    }
    if url.query().is_some() || url.fragment().is_some() {
        return Err(unsafe_url(
            "base URL must not include a query string or fragment",
        ));
    }

    let host = url
        .host()
        .ok_or_else(|| unsafe_url("base URL is missing a host"))?;
    check_blocked_host(&host)?;

    let loopback = is_loopback_host(&host);
    if scheme == "http" {
        if !loopback {
            return Err(unsafe_url(
                "http:// is only allowed for localhost, 127.0.0.1, or [::1]",
            ));
        }
        if !provider.allows_loopback_http() {
            return Err(unsafe_url(format!(
                "{provider} requires https://; choose Ollama or OpenAI-Compatible for local http:// servers"
            )));
        }
    }

    Ok(url)
}

/// Returns true only for `localhost`, `127.0.0.1`, and `[::1]`.
pub fn is_loopback_host(host: &Host<&str>) -> bool {
    match host {
        Host::Domain(domain) => domain.eq_ignore_ascii_case("localhost"),
        Host::Ipv4(ipv4) => *ipv4 == Ipv4Addr::LOCALHOST,
        Host::Ipv6(ipv6) => *ipv6 == Ipv6Addr::LOCALHOST,
    }
}

/// Builds the full streaming endpoint URL for `provider` from a validated base URL.
pub fn resolve_endpoint_url(
    provider: AiProviderKind,
    base_url: &Url,
    model: &str,
) -> Result<Url, AiError> {
    validate_model_name(model)?;
    let mut url = base_url.clone();
    let trimmed_path = url.path().trim_end_matches('/').to_string();

    match provider {
        AiProviderKind::OpenAi | AiProviderKind::OpenRouter | AiProviderKind::OpenAiCompatible => {
            let next_path = if trimmed_path.is_empty() {
                "/v1/chat/completions".to_string()
            } else if trimmed_path.ends_with("/chat/completions") {
                trimmed_path
            } else {
                format!("{trimmed_path}/chat/completions")
            };
            url.set_path(&next_path);
        }
        AiProviderKind::Anthropic => {
            let next_path = if trimmed_path.is_empty() {
                "/v1/messages".to_string()
            } else if trimmed_path.ends_with("/messages") {
                trimmed_path
            } else {
                format!("{trimmed_path}/messages")
            };
            url.set_path(&next_path);
        }
        AiProviderKind::Gemini => {
            let clean_model = model.trim().strip_prefix("models/").unwrap_or(model.trim());
            if clean_model.is_empty() || clean_model.contains('/') || clean_model.contains(':') {
                return Err(AiError::InvalidModel {
                    reason: format!("invalid Gemini model identifier `{model}`"),
                });
            }
            let prefix = if trimmed_path.is_empty() {
                "/v1beta"
            } else {
                trimmed_path.as_str()
            };
            url.set_path(&format!(
                "{prefix}/models/{clean_model}:streamGenerateContent"
            ));
            url.set_query(Some("alt=sse"));
        }
        AiProviderKind::Ollama => {
            let next_path = if trimmed_path.ends_with("/api/chat") {
                trimmed_path
            } else if trimmed_path.ends_with("/api") {
                format!("{trimmed_path}/chat")
            } else {
                format!("{trimmed_path}/api/chat")
            };
            url.set_path(&next_path);
        }
    }

    Ok(url)
}

fn check_blocked_host(host: &Host<&str>) -> Result<(), AiError> {
    match host {
        Host::Domain(domain) => {
            let lower = domain.trim_end_matches('.').to_ascii_lowercase();
            if BLOCKED_METADATA_HOSTS.contains(&lower.as_str()) {
                return Err(unsafe_url(format!(
                    "cloud metadata host `{domain}` is blocked"
                )));
            }
            if let Ok(ip) = lower.parse::<IpAddr>() {
                check_blocked_ip(ip)?;
            }
            Ok(())
        }
        Host::Ipv4(ipv4) => check_blocked_ipv4(*ipv4),
        Host::Ipv6(ipv6) => check_blocked_ipv6(*ipv6),
    }
}

fn check_blocked_ip(ip: IpAddr) -> Result<(), AiError> {
    match ip {
        IpAddr::V4(ipv4) => check_blocked_ipv4(ipv4),
        IpAddr::V6(ipv6) => check_blocked_ipv6(ipv6),
    }
}

fn check_blocked_ipv4(ipv4: Ipv4Addr) -> Result<(), AiError> {
    let octets = ipv4.octets();
    let is_alibaba_metadata = octets == [100, 100, 100, 200];
    if ipv4.is_link_local()
        || ipv4.is_unspecified()
        || ipv4.is_broadcast()
        || ipv4.is_multicast()
        || is_alibaba_metadata
    {
        return Err(unsafe_url(format!(
            "link-local, metadata, or special IPv4 address `{ipv4}` is blocked"
        )));
    }
    Ok(())
}

fn check_blocked_ipv6(ipv6: Ipv6Addr) -> Result<(), AiError> {
    if let Some(mapped) = ipv6.to_ipv4_mapped() {
        return check_blocked_ipv4(mapped);
    }
    let aws_imds_v6 = Ipv6Addr::new(0xfd00, 0x0ec2, 0, 0, 0, 0, 0, 0x0254);
    if ipv6.is_unspecified()
        || ipv6.is_multicast()
        || ipv6.is_unicast_link_local()
        || ipv6 == aws_imds_v6
    {
        return Err(unsafe_url(format!(
            "link-local, metadata, or special IPv6 address `{ipv6}` is blocked"
        )));
    }
    Ok(())
}

fn raw_url_has_dot_segment(raw: &str) -> bool {
    let Some((_, after_scheme)) = raw.split_once("://") else {
        return false;
    };
    let without_tail = after_scheme
        .split(['?', '#'])
        .next()
        .unwrap_or(after_scheme);
    let Some((_, path)) = without_tail.split_once('/') else {
        return false;
    };
    path.split('/')
        .any(|segment| segment == "." || segment == "..")
}

fn unsafe_url(reason: impl Into<String>) -> AiError {
    AiError::UnsafeUrl {
        reason: reason.into(),
    }
}
