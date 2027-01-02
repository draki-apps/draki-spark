use spark_plugin_guest::{HostApi, HttpHeader, HttpRequest};

use crate::items::{auth_notice_item, parse_results};
use crate::{MAX_RESULTS, ResultItem, USER_AGENT};

pub(crate) const GITHUB_TOKEN_SECRET_ACCOUNT: &str = "github_token";

pub(crate) enum Remote {
    Cancelled,
    Unavailable,
    AuthNotice(Box<ResultItem>),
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
    let Some((request, token_present)) = build_request_with_auth_state(host, terms) else {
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
    if matches!(response.status, 401 | 403) {
        if token_present {
            host.log(
                "warn",
                &format!(
                    "github search returned HTTP {}; update or clear your GitHub token in Settings -> Plugins",
                    response.status
                ),
            );
        } else {
            host.log(
                "warn",
                &format!(
                    "github search returned HTTP {} without a GitHub token; save a token in Settings -> Plugins",
                    response.status
                ),
            );
        }
        return Remote::AuthNotice(Box::new(auth_notice_item(token_present, response.status)));
    }
    if response.status < 200 || response.status >= 300 {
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

#[cfg(test)]
pub(crate) fn build_request(host: &impl HostApi, terms: &str) -> Option<HttpRequest> {
    build_request_with_auth_state(host, terms).map(|(req, _)| req)
}

fn build_request_with_auth_state(host: &impl HostApi, terms: &str) -> Option<(HttpRequest, bool)> {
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
    let auth = authorization_header(host);
    let token_present = auth.is_some();
    if let Some(header) = auth {
        headers.push(header);
    }
    Some((
        HttpRequest {
            method: "GET".to_string(),
            url,
            headers,
            body: None,
            timeout_ms: Some(3_500),
        },
        token_present,
    ))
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
            host.log(
                "warn",
                &format!("github token unavailable from secret store: {err}"),
            );
            None
        }
    }
}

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
