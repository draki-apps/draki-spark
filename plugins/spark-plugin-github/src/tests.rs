use std::cell::RefCell;

use spark_plugin_guest::{HostApi, HttpHeader, HttpRequest, HttpResponse, QueryInput};

use crate::plan::{GITHUB_TOKEN_SECRET_ACCOUNT, authorization_header, build_request};
use crate::query_with;

struct MockGithubHost {
    secret: Result<Option<String>, String>,
    legacy_kv_token: Option<String>,
    http_reply: Result<HttpResponse, String>,
    requests: RefCell<Vec<HttpRequest>>,
    logs: RefCell<Vec<(String, String)>>,
}

impl Default for MockGithubHost {
    fn default() -> Self {
        Self {
            secret: Ok(None),
            legacy_kv_token: None,
            http_reply: Ok(HttpResponse {
                status: 200,
                headers: Vec::new(),
                body: br#"{"items":[{"full_name":"draki-apps/spark","stargazers_count":42}]}"#
                    .to_vec(),
            }),
            requests: RefCell::new(Vec::new()),
            logs: RefCell::new(Vec::new()),
        }
    }
}

impl HostApi for MockGithubHost {
    fn secret_get(&self, account: &str) -> Result<Option<String>, String> {
        assert_eq!(account, GITHUB_TOKEN_SECRET_ACCOUNT);
        self.secret.clone()
    }

    fn kv_get(&self, _key: &str) -> Option<String> {
        self.legacy_kv_token.clone()
    }

    fn http_fetch(&self, req: &HttpRequest) -> Result<HttpResponse, String> {
        self.requests.borrow_mut().push(req.clone());
        self.http_reply.clone()
    }

    fn log(&self, level: &str, message: &str) {
        self.logs
            .borrow_mut()
            .push((level.to_string(), message.to_string()));
    }
}

fn find_header<'a>(headers: &'a [HttpHeader], name: &str) -> Option<&'a str> {
    headers
        .iter()
        .find(|header| header.name.eq_ignore_ascii_case(name))
        .map(|header| header.value.as_str())
}

#[test]
fn reads_trimmed_pat_from_secret_store_and_ignores_legacy_kv() {
    let host = MockGithubHost {
        secret: Ok(Some("  ghp_keychain_secret_123  ".to_string())),
        legacy_kv_token: Some("ghp_plaintext_kv_should_be_ignored".to_string()),
        ..MockGithubHost::default()
    };
    let header = authorization_header(&host).expect("expected Bearer header");
    assert_eq!(header.name, "Authorization");
    assert_eq!(header.value, "Bearer ghp_keychain_secret_123");

    let req = build_request(&host, "spark").expect("expected request");
    assert_eq!(
        find_header(&req.headers, "authorization"),
        Some("Bearer ghp_keychain_secret_123")
    );
}

#[test]
fn unset_or_blank_secret_falls_back_cleanly_to_public_search() {
    for secret in [Ok(None), Ok(Some("   ".to_string()))] {
        let host = MockGithubHost {
            secret,
            legacy_kv_token: Some("ghp_legacy_kv".to_string()),
            ..MockGithubHost::default()
        };
        assert!(authorization_header(&host).is_none());
        let results = query_with(
            &host,
            QueryInput {
                raw_query: "gh spark".to_string(),
                trigger: Some("gh".to_string()),
                terms: "spark".to_string(),
                limit: 10,
            },
        )
        .unwrap();
        assert_eq!(results[0].title, "draki-apps/spark");
        let recorded = host.requests.borrow();
        assert_eq!(recorded.len(), 1);
        assert!(find_header(&recorded[0].headers, "authorization").is_none());
    }
}

#[test]
fn unset_token_on_http_403_surfaces_keychain_setup_guidance() {
    let host = MockGithubHost {
        secret: Ok(None),
        http_reply: Ok(HttpResponse {
            status: 403,
            headers: Vec::new(),
            body: br#"{"message":"API rate limit exceeded"}"#.to_vec(),
        }),
        ..MockGithubHost::default()
    };
    let results = query_with(
        &host,
        QueryInput {
            raw_query: "gh tokio".to_string(),
            trigger: Some("gh".to_string()),
            terms: "tokio".to_string(),
            limit: 10,
        },
    )
    .unwrap();
    assert_eq!(results[0].id, "github-auth-notice");
    assert!(results[0].title.contains("GitHub token not set"));
    assert!(results[0].subtitle.contains("OS Keychain"));
    assert!(results.iter().any(|item| item.id == "open-github"));
}

#[test]
fn secret_store_error_or_rejected_token_never_leaks_secret_value() {
    let err_host = MockGithubHost {
        secret: Err("secret capability unavailable".to_string()),
        ..MockGithubHost::default()
    };
    let items = query_with(
        &err_host,
        QueryInput {
            raw_query: "gh spark".to_string(),
            trigger: Some("gh".to_string()),
            terms: "spark".to_string(),
            limit: 10,
        },
    )
    .unwrap();
    assert_eq!(items[0].title, "draki-apps/spark");
    assert_eq!(err_host.logs.borrow().len(), 1);

    let secret_value = "ghp_super_sensitive_pat";
    let rejected_host = MockGithubHost {
        secret: Ok(Some(secret_value.to_string())),
        http_reply: Ok(HttpResponse {
            status: 401,
            headers: Vec::new(),
            body: br#"{"message":"Bad credentials"}"#.to_vec(),
        }),
        ..MockGithubHost::default()
    };
    let rejected_items = query_with(
        &rejected_host,
        QueryInput {
            raw_query: "gh spark".to_string(),
            trigger: Some("gh".to_string()),
            terms: "spark".to_string(),
            limit: 10,
        },
    )
    .unwrap();
    assert_eq!(rejected_items[0].id, "github-auth-notice");
    assert!(rejected_items[0].title.contains("rejected"));
    for item in &rejected_items {
        assert!(!item.title.contains(secret_value));
        assert!(!item.subtitle.contains(secret_value));
    }
    for (_, log_msg) in rejected_host.logs.borrow().iter() {
        assert!(!log_msg.contains(secret_value), "{log_msg}");
    }
}
