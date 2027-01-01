//! Tracking-parameter cleanup for http(s) URLs.

use url::{Host, Url};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CleanUrlResult {
    pub original: String,
    pub cleaned: String,
    pub removed_params: Vec<String>,
}

const TRACKING: &[&str] = &[
    "_hsenc",
    "_hsmi",
    "chksm",
    "dclid",
    "fbclid",
    "from_spmid",
    "gbraid",
    "gclid",
    "igsh",
    "igshid",
    "isappinstalled",
    "mc_cid",
    "mc_eid",
    "mkt_tok",
    "msclkid",
    "ref_src",
    "ref_url",
    "share_from",
    "share_medium",
    "share_plat",
    "share_session_id",
    "share_source",
    "share_tag",
    "si",
    "spm",
    "spm_id_from",
    "ttclid",
    "twclid",
    "vd_source",
    "wbraid",
    "wx_header",
    "yclid",
];

pub fn clean_url(raw: &str) -> Option<CleanUrlResult> {
    let original = raw.trim();
    if original.is_empty() {
        return None;
    }
    let mut parsed = Url::parse(original).ok()?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return None;
    }
    let pairs: Vec<(String, String)> = parsed
        .query_pairs()
        .map(|(key, value)| (key.into_owned(), value.into_owned()))
        .collect();
    let mut kept = Vec::new();
    let mut removed_params = Vec::new();
    for (key, value) in pairs {
        if is_tracking_param(&key) {
            removed_params.push(key);
        } else {
            kept.push((key, value));
        }
    }
    if kept.is_empty() {
        parsed.set_query(None);
    } else {
        parsed.query_pairs_mut().clear().extend_pairs(&kept);
    }
    if parsed.query().is_some_and(str::is_empty) {
        parsed.set_query(None);
    }
    let text = parsed.to_string();
    Some(CleanUrlResult {
        original: original.to_owned(),
        cleaned: text.strip_suffix('?').unwrap_or(&text).to_owned(),
        removed_params,
    })
}

fn is_tracking_param(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.starts_with("utm_") || TRACKING.binary_search(&lower.as_str()).is_ok()
}

pub fn fetch_host_allowed(raw: &str) -> bool {
    let Ok(parsed) = Url::parse(raw.trim()) else {
        return false;
    };
    if parsed.scheme() != "https" {
        return false;
    }
    match parsed.host() {
        Some(Host::Domain(domain)) => {
            let host = domain.trim_end_matches('.').to_ascii_lowercase();
            !host.is_empty()
                && host != "localhost"
                && !host.ends_with(".localhost")
                && host.parse::<std::net::Ipv4Addr>().is_err()
        }
        _ => false,
    }
}
