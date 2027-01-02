use spark_plugin_guest::{HostApi, HttpHeader, HttpRequest};

use crate::cache::{MAX_CACHED_HITS, lookup_cached, redact_secrets, store_cached};
use crate::hints::http_error_hint;
use crate::items::{hit_to_result_item, parse_cached_hits};
use crate::{MAX_RESULTS, ResultItem, USER_AGENT};

pub(crate) const GITHUB_TOKEN_SECRET_ACCOUNT: &str = "github_token";

pub(crate) enum Remote {
    Cancelled,
    Unavailable,
    Diagnostic(Box<ResultItem>),
    Items {
        items: Vec<ResultItem>,
        from_cache: bool,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum SearchPlan {
    Repos { query: String },
    Issues { query: String, prs_only: bool },
}

impl SearchPlan {
    pub(crate) fn scope_key(&self) -> &'static str {
        match self {
            Self::Repos { .. } => "repos",
            Self::Issues { prs_only: true, .. } => "prs",
            Self::Issues {
                prs_only: false, ..
            } => "issues",
        }
    }

    pub(crate) fn query(&self) -> &str {
        match self {
            Self::Repos { query } | Self::Issues { query, .. } => query,
        }
    }
}

pub(crate) fn resolve_search(host: &impl HostApi, terms: &str) -> Remote {
    if host.is_canceled() {
        return Remote::Cancelled;
    }
    let plan = search_plan(terms);
    if plan.query().is_empty() {
        return Remote::Unavailable;
    }
    if let Some(cached_items) = lookup_cached(host, plan.scope_key(), plan.query()) {
        return Remote::Items {
            items: cached_items,
            from_cache: true,
        };
    }

    let token = read_github_token(host);
    let request = build_request_from_plan(&plan, token.as_deref());
    let response = match host.http_fetch(&request) {
        Ok(response) => response,
        Err(err) => {
            let safe_err = redact_secrets(&err, token.as_deref());
            host.log("warn", &format!("github search failed: {safe_err}"));
            return Remote::Unavailable;
        }
    };
    if host.is_canceled() {
        return Remote::Cancelled;
    }
    if response.status < 200 || response.status >= 300 {
        host.log(
            "warn",
            &format!("github search returned HTTP {}", response.status),
        );
        if matches!(response.status, 401 | 403 | 429) {
            return Remote::Diagnostic(Box::new(http_error_hint(
                response.status,
                &response.headers,
                &response.body,
                token.as_deref(),
                terms,
            )));
        }
        return Remote::Unavailable;
    }
    let Some(hits) = parse_cached_hits(&plan, &response.body) else {
        host.log("warn", "github search response was not usable JSON");
        return Remote::Unavailable;
    };
    store_cached(host, plan.scope_key(), plan.query(), hits.clone());
    let items = hits
        .iter()
        .take(MAX_RESULTS)
        .enumerate()
        .map(|(index, hit)| {
            let base = if matches!(plan, SearchPlan::Repos { .. }) {
                2_000
            } else {
                1_900
            };
            let offset = i64::try_from(index).unwrap_or(0);
            hit_to_result_item(hit, base - offset)
        })
        .collect();
    Remote::Items {
        items,
        from_cache: false,
    }
}

#[cfg(test)]
pub(crate) fn build_request(host: &impl HostApi, terms: &str) -> Option<HttpRequest> {
    let plan = search_plan(terms);
    if plan.query().is_empty() {
        return None;
    }
    let token = read_github_token(host);
    Some(build_request_from_plan(&plan, token.as_deref()))
}

fn build_request_from_plan(plan: &SearchPlan, token: Option<&str>) -> HttpRequest {
    let path = match plan {
        SearchPlan::Repos { .. } => "search/repositories",
        SearchPlan::Issues { .. } => "search/issues",
    };
    let url = format!(
        "https://api.github.com/{path}?q={}&per_page={MAX_CACHED_HITS}",
        encode_query_component(plan.query())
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
    if let Some(token) = token {
        headers.push(HttpHeader {
            name: "Authorization".to_string(),
            value: format!("Bearer {token}"),
        });
    }
    HttpRequest {
        method: "GET".to_string(),
        url,
        headers,
        body: None,
        timeout_ms: Some(3_500),
    }
}

pub(crate) fn read_github_token(host: &impl HostApi) -> Option<String> {
    match host.secret_get(GITHUB_TOKEN_SECRET_ACCOUNT) {
        Ok(Some(raw)) => {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed.to_string())
            }
        }
        Ok(None) => None,
        Err(err) => {
            let safe_err = redact_secrets(&err, None);
            host.log(
                "warn",
                &format!("github token unavailable from secret store: {safe_err}"),
            );
            None
        }
    }
}

#[cfg(test)]
pub(crate) fn authorization_header(host: &impl HostApi) -> Option<HttpHeader> {
    let token = read_github_token(host)?;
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
            prs_only: false,
        };
    }
    if let Some(rest) = strip_prefix_ignore_ascii_case(trimmed, "pr:") {
        let rest = rest.trim();
        let query = if rest.is_empty() {
            "is:pr".to_string()
        } else {
            format!("is:pr {rest}")
        };
        return SearchPlan::Issues {
            query,
            prs_only: true,
        };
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
    let byte_len: usize = value
        .chars()
        .take(prefix.chars().count())
        .map(char::len_utf8)
        .sum();
    value.get(byte_len..)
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
