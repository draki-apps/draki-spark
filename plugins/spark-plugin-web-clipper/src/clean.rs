//! Tracking-parameter cleanup and SSRF-safe host validation for http(s) URLs.

use url::{Host, Url};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CleanUrlResult {
    pub original: String,
    pub cleaned: String,
    pub removed_params: Vec<String>,
}

// Keep strictly sorted ASCII-lowercase for `binary_search`.
const TRACKING: &[&str] = &[
    "_ga",
    "_gl",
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
    "oly_anon_id",
    "oly_enc_id",
    "rb_clickid",
    "ref_src",
    "ref_url",
    "s_kwcid",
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
    "vero_id",
    "wbraid",
    "wickedid",
    "wx_header",
    "yclid",
    "zanpid",
];

pub fn clean_url(raw: &str) -> Option<CleanUrlResult> {
    let original = raw
        .trim()
        .trim_matches(|ch| matches!(ch, '<' | '>' | '"' | '\''));
    if original.is_empty()
        || original
            .chars()
            .any(|ch| ch.is_control() || matches!(ch, '\u{2028}' | '\u{2029}'))
    {
        return None;
    }
    let normalized = if original.len() >= 4 && original.get(..4)?.eq_ignore_ascii_case("www.") {
        format!("https://{original}")
    } else {
        original.to_owned()
    };
    let mut parsed = Url::parse(&normalized).ok()?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return None;
    }
    if !parsed.username().is_empty() || parsed.password().is_some() || parsed.host_str().is_none() {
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
    if name.len() >= 4 && name.as_bytes()[..4].eq_ignore_ascii_case(b"utm_") {
        return true;
    }
    TRACKING
        .binary_search_by(|entry| cmp_ascii_ci(entry, name))
        .is_ok()
}

fn cmp_ascii_ci(a: &str, b: &str) -> std::cmp::Ordering {
    for (ab, bb) in a.bytes().zip(b.bytes()) {
        let ord = ab.to_ascii_lowercase().cmp(&bb.to_ascii_lowercase());
        if ord != std::cmp::Ordering::Equal {
            return ord;
        }
    }
    a.len().cmp(&b.len())
}

pub fn fetch_host_allowed(raw: &str) -> bool {
    let Ok(parsed) = Url::parse(raw.trim()) else {
        return false;
    };
    if parsed.scheme() != "https" || !parsed.username().is_empty() || parsed.password().is_some() {
        return false;
    }
    match parsed.host() {
        Some(Host::Domain(domain)) => {
            let host = domain.trim_end_matches('.').to_ascii_lowercase();
            !host.is_empty()
                && host.contains('.')
                && host != "localhost"
                && !host.ends_with(".localhost")
                && !host.ends_with(".local")
                && !host.ends_with(".internal")
                && !host.ends_with(".home.arpa")
                && host.parse::<std::net::Ipv4Addr>().is_err()
                && host.parse::<std::net::Ipv6Addr>().is_err()
        }
        _ => false,
    }
}
