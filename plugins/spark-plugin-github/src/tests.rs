use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;

use spark_plugin_guest::{HostApi, HttpHeader, HttpRequest, HttpResponse, QueryInput};

use crate::cache::{CACHE_TTL_MS, redact_secrets};
use crate::items::truncate_utf8_chars;
use crate::plan::{GITHUB_TOKEN_SECRET_ACCOUNT, authorization_header, build_request};
use crate::{execute_with, query_with};

struct MockHost {
    now_ms: Cell<u64>,
    secret: RefCell<Result<Option<String>, String>>,
    kv: RefCell<BTreeMap<String, String>>,
    responses: RefCell<Vec<Result<HttpResponse, String>>>,
    requests: RefCell<Vec<HttpRequest>>,
    logs: RefCell<Vec<String>>,
    canceled: bool,
}

impl MockHost {
    fn new() -> Self {
        Self {
            now_ms: Cell::new(10_000),
            secret: RefCell::new(Ok(None)),
            kv: RefCell::new(BTreeMap::new()),
            responses: RefCell::new(Vec::new()),
            requests: RefCell::new(Vec::new()),
            logs: RefCell::new(Vec::new()),
            canceled: false,
        }
    }

    fn set_secret(&self, val: Result<Option<String>, String>) {
        *self.secret.borrow_mut() = val;
    }

    fn push_json(&self, status: u16, headers: Vec<HttpHeader>, body: &str) {
        self.responses.borrow_mut().push(Ok(HttpResponse {
            status,
            headers,
            body: body.as_bytes().to_vec(),
        }));
    }
}

impl HostApi for MockHost {
    fn is_canceled(&self) -> bool {
        self.canceled
    }

    fn now_unix_ms(&self) -> u64 {
        self.now_ms.get()
    }

    fn secret_get(&self, account: &str) -> Result<Option<String>, String> {
        assert_eq!(account, GITHUB_TOKEN_SECRET_ACCOUNT);
        self.secret.borrow().clone()
    }

    fn kv_get(&self, key: &str) -> Option<String> {
        self.kv.borrow().get(key).cloned()
    }

    fn kv_set(&self, key: &str, value: &str) -> Result<(), String> {
        self.kv
            .borrow_mut()
            .insert(key.to_string(), value.to_string());
        Ok(())
    }

    fn log(&self, _level: &str, message: &str) {
        self.logs.borrow_mut().push(message.to_string());
    }

    fn http_fetch(&self, req: &HttpRequest) -> Result<HttpResponse, String> {
        self.requests.borrow_mut().push(req.clone());
        let mut queue = self.responses.borrow_mut();
        if queue.is_empty() {
            return Err("unexpected http_fetch call".to_string());
        }
        queue.remove(0)
    }
}

fn q(terms: &str) -> QueryInput {
    QueryInput {
        raw_query: format!("gh {terms}"),
        trigger: Some("gh".to_string()),
        terms: terms.to_string(),
        limit: 12,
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
    let host = MockHost::new();
    host.set_secret(Ok(Some("  ghp_keychain_secret_123  ".to_string())));
    host.kv_set("github_token", "ghp_plaintext_kv_should_be_ignored")
        .unwrap();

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
fn unset_blank_or_errored_secret_falls_back_cleanly_to_public_search() {
    for secret in [
        Ok(None),
        Ok(Some("   ".to_string())),
        Err("secret capability unavailable".to_string()),
    ] {
        let host = MockHost::new();
        host.set_secret(secret);
        host.kv_set("github_token", "ghp_legacy_kv").unwrap();
        host.push_json(
            200,
            Vec::new(),
            r#"{"items":[{"full_name":"draki-apps/spark","stargazers_count":42}]}"#,
        );
        assert!(authorization_header(&host).is_none());
        let results = query_with(&host, q("spark")).unwrap();
        assert_eq!(results[0].title, "draki-apps/spark");
        let recorded = host.requests.borrow();
        assert_eq!(recorded.len(), 1);
        assert!(find_header(&recorded[0].headers, "authorization").is_none());
    }
}

#[test]
fn kv_cache_serves_exact_and_typing_refinements_until_ttl_or_explicit_refresh() {
    let host = MockHost::new();
    host.push_json(
        200,
        Vec::new(),
        r#"{"items":[
            {"full_name":"tokio-rs/tokio","html_url":"https://github.com/tokio-rs/tokio","description":"Async runtime for Rust","stargazers_count":27000,"language":"Rust"},
            {"full_name":"tokio-rs/axum","html_url":"https://github.com/tokio-rs/axum","description":"Ergonomic web framework","stargazers_count":20000,"language":"Rust"},
            {"full_name":"tokio-rs/tracing","html_url":"https://github.com/tokio-rs/tracing","description":"Structured diagnostics","stargazers_count":5500,"language":"Rust"}
        ]}"#,
    );

    let first = query_with(&host, q("tokio")).unwrap();
    assert_eq!(host.requests.borrow().len(), 1);
    assert_eq!(first[0].title, "tokio-rs/tokio");

    host.now_ms.set(10_000 + 30_000);
    let exact = query_with(&host, q("  TOKIO  ")).unwrap();
    assert_eq!(host.requests.borrow().len(), 1);
    assert_eq!(exact[0].title, "tokio-rs/tokio");
    assert!(exact.iter().any(|item| item.id == "github:refresh"));

    let refined = query_with(&host, q("tokio axum")).unwrap();
    assert_eq!(host.requests.borrow().len(), 1);
    assert_eq!(refined[0].title, "tokio-rs/axum");

    let refresh_outcome = execute_with(&host, "refresh".to_string(), "tokio".to_string()).unwrap();
    assert!(refresh_outcome.refresh_results);
    assert!(!refresh_outcome.close_launcher);

    host.push_json(
        200,
        Vec::new(),
        r#"{"items":[{"full_name":"tokio-rs/mio","stargazers_count":6100}]}"#,
    );
    let after_refresh = query_with(&host, q("tokio")).unwrap();
    assert_eq!(host.requests.borrow().len(), 2);
    assert_eq!(after_refresh[0].title, "tokio-rs/mio");

    host.now_ms.set(host.now_ms.get() + CACHE_TTL_MS);
    host.push_json(
        200,
        Vec::new(),
        r#"{"items":[{"full_name":"tokio-rs/prost","stargazers_count":4300}]}"#,
    );
    let after_ttl = query_with(&host, q("tokio")).unwrap();
    assert_eq!(host.requests.borrow().len(), 3);
    assert_eq!(after_ttl[0].title, "tokio-rs/prost");
}

#[test]
fn surfaces_401_and_403_rate_limit_hints_and_never_echoes_raw_tokens() {
    let host = MockHost::new();
    let secret = "ghp_SuperSecretTokenValue123456789";
    let pat2 = "github_pat_11AABBCC_SecretFineGrainedToken99";

    host.push_json(
        403,
        vec![HttpHeader {
            name: "X-RateLimit-Remaining".to_string(),
            value: "0".to_string(),
        }],
        r#"{"message":"API rate limit exceeded for 203.0.113.9."}"#,
    );
    let rate_items = query_with(&host, q("rust")).unwrap();
    assert!(rate_items[0].title.contains("rate limit"));
    assert!(rate_items[0].subtitle.contains("OS Keychain"));
    assert_eq!(
        rate_items[0].primary_action.target,
        "https://github.com/settings/tokens"
    );
    assert!(rate_items.iter().any(|item| item.title == "Open GitHub"));

    host.set_secret(Ok(Some(secret.to_string())));
    host.push_json(
        401,
        Vec::new(),
        &format!(r#"{{"message":"Bad credentials for Bearer {secret} and {pat2}"}}"#),
    );
    let auth_items = query_with(&host, q("issue:bug")).unwrap();
    assert_eq!(auth_items[0].id, "github:hint:auth-401");
    assert!(auth_items[0].title.contains("401"));
    assert_eq!(
        auth_items[0].preview_text.as_deref(),
        Some("Bad credentials for Bearer [REDACTED] and [REDACTED]")
    );
    {
        let requests = host.requests.borrow();
        let auth_req = &requests[1];
        assert_eq!(
            auth_req.url,
            "https://api.github.com/search/issues?q=bug&per_page=12"
        );
        assert!(
            auth_req
                .headers
                .iter()
                .any(|h| h.name == "Authorization" && h.value == format!("Bearer {secret}"))
        );
    }

    host.responses.borrow_mut().push(Err(format!(
        "TLS reset while sending Authorization: Bearer {secret}"
    )));
    let degraded = query_with(&host, q("pr:fix")).unwrap();
    assert!(degraded.iter().any(|item| item.id == "open-github"));
    assert_eq!(
        host.requests.borrow()[2].url,
        "https://api.github.com/search/issues?q=is%3Apr%20fix&per_page=12"
    );

    for item in &auth_items {
        let combined = format!("{} {} {:?}", item.title, item.subtitle, item.preview_text);
        assert!(!combined.contains(secret), "leaked secret in {combined}");
        assert!(!combined.contains(pat2), "leaked pat2 in {combined}");
    }
    let logs = host.logs.borrow();
    assert!(logs.iter().any(|line| line.contains("[REDACTED]")));
    for log_line in logs.iter() {
        assert!(!log_line.contains(secret));
        assert!(!log_line.contains(pat2));
    }
    assert_eq!(
        redact_secrets("token custom_raw_secret failed", Some("custom_raw_secret")),
        "token [REDACTED] failed"
    );
}

#[test]
fn parses_issues_and_prs_and_blocks_unsafe_execute_urls() {
    let host = MockHost::new();
    host.push_json(
        200,
        Vec::new(),
        r#"{"items":[
            {"title":"Fix Wasm fuel limit","html_url":"https://github.com/draki-apps/spark/pull/42","number":42,"state":"open","pull_request":{"url":"https://api.github.com/repos/draki-apps/spark/pulls/42"}},
            {"title":"Support Linux Wayland","html_url":"https://github.com/draki-apps/spark/issues/19","number":19,"state":"closed"}
        ]}"#,
    );
    let items = query_with(&host, q("issue:spark")).unwrap();
    assert_eq!(items[0].title, "Fix Wasm fuel limit");
    assert_eq!(items[0].badge.as_deref(), Some("PR"));
    assert_eq!(items[0].subtitle, "#42 · open");
    assert_eq!(items[1].badge.as_deref(), Some("Issue"));
    assert_eq!(items[1].subtitle, "#19 · closed");

    let ok_open = execute_with(
        &host,
        "open-repo".to_string(),
        "https://github.com/draki-apps/spark".to_string(),
    )
    .unwrap();
    assert_eq!(
        ok_open.open_url.as_deref(),
        Some("https://github.com/draki-apps/spark")
    );

    for unsafe_url in [
        "javascript:alert(1)",
        "file:///etc/passwd",
        "https://bad url",
    ] {
        let blocked = execute_with(&host, "open-repo".to_string(), unsafe_url.to_string()).unwrap();
        assert!(blocked.open_url.is_none());
    }
}

#[test]
fn utf8_truncation_handles_cjk_and_emoji_without_panicking() {
    let text = "高性能 Rust 桌面启动器 🚀🔥 支持中文与 Emoji 截断";
    for max in 0..=text.chars().count() + 2 {
        let truncated = truncate_utf8_chars(text, max);
        assert!(truncated.chars().count() <= max);
    }
    assert_eq!(truncate_utf8_chars("你好世界", 3), "你好…");
    assert_eq!(truncate_utf8_chars("你好", 5), "你好");
}
