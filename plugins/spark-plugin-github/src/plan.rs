use spark_plugin_guest::{HostApi, HttpHeader, HttpRequest};

use crate::items::parse_results;
use crate::{MAX_RESULTS, ResultItem, USER_AGENT};

pub(crate) enum Remote {
    Cancelled,
    Unavailable,
    Items(Vec<ResultItem>),
}

pub(crate) enum SearchPlan {
    Repos { query: String },
    Issues { query: String },
}

pub(crate) fn fetch_remote(host: &impl HostApi, terms: &str) -> Remote {
    if host.is_canceled() {
        return Remote::Cancelled;
    }
    let Some(request) = build_request(host, terms) else {
        return Remote::Unavailable;
    };
    let response = match host.http_fetch(&request) {
        Ok(response) => response,
        Err(err) => {
            host.log("warn", &format!("github search failed: {err}"));
            return Remote::Unavailable;
        }
    };
    if host.is_canceled() {
        return Remote::Cancelled;
    }
    if !(200..300).contains(&response.status) {
        host.log(
            "warn",
            &format!("github search returned HTTP {}", response.status),
        );
        return Remote::Unavailable;
    }
    match parse_results(terms, &response.body) {
        Some(items) => Remote::Items(items),
        None => {
            host.log("warn", "github search response was not usable JSON");
            Remote::Unavailable
        }
    }
}

pub(crate) fn build_request(host: &impl HostApi, terms: &str) -> Option<HttpRequest> {
    let plan = search_plan(terms);
    let query = match &plan {
        SearchPlan::Repos { query } | SearchPlan::Issues { query } => query,
    };
    if query.is_empty() {
        return None;
    }
    let path = match plan {
        SearchPlan::Repos { .. } => "search/repositories",
        SearchPlan::Issues { .. } => "search/issues",
    };
    let url = format!(
        "https://api.github.com/{path}?q={}&per_page={MAX_RESULTS}",
        encode_query_component(query)
    );
    let mut headers = vec![
        HttpHeader {
            name: "User-Agent".to_string(),
            value: USER_AGENT.to_string(),
        },
        HttpHeader {
            name: "Accept".to_string(),
            value: "application/vnd.github+json".to_string(),
        },
    ];
    if let Some(header) = authorization_header(host) {
        headers.push(header);
    }
    Some(HttpRequest {
        method: "GET".to_string(),
        url,
        headers,
        body: None,
        timeout_ms: Some(3_500),
    })
}

pub(crate) fn authorization_header(host: &impl HostApi) -> Option<HttpHeader> {
    let token = host
        .kv_get("github_token")
        .or_else(|| host.kv_get("token"))?;
    let token = token.trim();
    if token.is_empty() {
        return None;
    }
    Some(HttpHeader {
        name: "Authorization".to_string(),
        value: format!("Bearer {token}"),
    })
}

pub(crate) fn search_plan(terms: &str) -> SearchPlan {
    let trimmed = terms.trim();
    if let Some(rest) = strip_prefix_ignore_ascii_case(trimmed, "issue:") {
        return SearchPlan::Issues {
            query: rest.trim().to_string(),
        };
    }
    if let Some(rest) = strip_prefix_ignore_ascii_case(trimmed, "pr:") {
        let rest = rest.trim();
        let query = if rest.is_empty() {
            "is:pr".to_string()
        } else {
            format!("is:pr {rest}")
        };
        return SearchPlan::Issues { query };
    }
    SearchPlan::Repos {
        query: trimmed.to_string(),
    }
}

pub(crate) fn strip_prefix_ignore_ascii_case<'a>(value: &'a str, prefix: &str) -> Option<&'a str> {
    let mut value_chars = value.chars();
    for expected in prefix.chars() {
        let found = value_chars.next()?;
        if !found.eq_ignore_ascii_case(&expected) {
            return None;
        }
    }
    Some(&value[prefix.len()..])
}

pub(crate) fn encode_query_component(input: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut encoded = String::with_capacity(input.len());
    for byte in input.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                encoded.push(byte as char);
            }
            _ => {
                encoded.push('%');
                encoded.push(HEX[(byte >> 4) as usize] as char);
                encoded.push(HEX[(byte & 0x0f) as usize] as char);
            }
        }
    }
    encoded
}
