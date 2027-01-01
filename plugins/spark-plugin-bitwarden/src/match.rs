//! Browser URL boosts for Bitwarden logins. Passwords are never part of a row.

use url::Url;

pub const EXACT_HOST_BOOST: i64 = 3_500;
pub const DOMAIN_BOOST: i64 = 3_000;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum HostMatch {
    Exact,
    Domain,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParsedHost {
    pub host: String,
    pub registrable: Option<String>,
}

pub fn boosted_score(
    textual: Option<i64>,
    site_match: Option<HostMatch>,
    login_intent: bool,
) -> Option<i64> {
    let boost = match site_match {
        Some(HostMatch::Exact) => EXACT_HOST_BOOST,
        Some(HostMatch::Domain) => DOMAIN_BOOST,
        None => 0,
    };
    match textual {
        Some(score) => Some(score.saturating_add(boost)),
        None if boost > 0 && login_intent => Some(boost),
        None => None,
    }
}

pub fn best_uri_match(uris: &[String], active: &ParsedHost) -> Option<HostMatch> {
    let mut best = None;
    for uri in uris {
        let Some(candidate) = parse_vault_uri(uri) else {
            continue;
        };
        match host_match(active, &candidate) {
            Some(HostMatch::Exact) => return Some(HostMatch::Exact),
            Some(HostMatch::Domain) => best = Some(HostMatch::Domain),
            None => {}
        }
    }
    best
}

pub fn host_match(active: &ParsedHost, candidate: &ParsedHost) -> Option<HostMatch> {
    if active.host == candidate.host {
        return Some(HostMatch::Exact);
    }
    match (&active.registrable, &candidate.registrable) {
        (Some(left), Some(right)) if left == right => Some(HostMatch::Domain),
        _ => None,
    }
}

pub fn parse_active_http_url(raw: &str) -> Option<ParsedHost> {
    let url = Url::parse(raw.trim()).ok()?;
    if !matches!(url.scheme(), "http" | "https") {
        return None;
    }
    parsed_host(&url)
}

pub fn parse_vault_uri(raw: &str) -> Option<ParsedHost> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Ok(url) = Url::parse(trimmed) {
        return matches!(url.scheme(), "http" | "https")
            .then(|| parsed_host(&url))
            .flatten();
    }
    let prefixed = match trimmed.strip_prefix("//") {
        Some(rest) => format!("https://{rest}"),
        None => format!("https://{trimmed}"),
    };
    parsed_host(&Url::parse(&prefixed).ok()?)
}

fn parsed_host(url: &Url) -> Option<ParsedHost> {
    let host = url.host_str()?.trim_matches('.').to_ascii_lowercase();
    if host.is_empty() || host.split('.').any(|label| label.is_empty()) {
        return None;
    }
    Some(ParsedHost {
        registrable: registrable_domain(&host),
        host,
    })
}

fn registrable_domain(host: &str) -> Option<String> {
    if host == "localhost" || host.parse::<std::net::IpAddr>().is_ok() {
        return None;
    }
    let labels: Vec<&str> = host.split('.').collect();
    if labels.len() < 2 {
        return None;
    }
    let suffix = format!("{}.{}", labels[labels.len() - 2], labels[labels.len() - 1]);
    if matches!(
        suffix.as_str(),
        "co.uk" | "com.au" | "co.jp" | "com.cn" | "github.io"
    ) {
        return (labels.len() >= 3).then(|| labels[labels.len() - 3..].join("."));
    }
    Some(labels[labels.len() - 2..].join("."))
}
