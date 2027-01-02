use std::cell::RefCell;

use spark_plugin_guest::{ActiveContext, HostApi, HttpRequest, HttpResponse, QueryInput};

use super::clean::{clean_url, fetch_host_allowed};
use super::items::{execute_with, query_with};
use super::markdown::html_to_markdown;
use super::text::truncate_chars;

struct Host {
    html: Option<String>,
    url: Option<String>,
    title: Option<String>,
    body: String,
    fetched: RefCell<Vec<String>>,
}

impl Host {
    fn empty() -> Self {
        Self {
            html: None,
            url: None,
            title: None,
            body: String::new(),
            fetched: RefCell::new(Vec::new()),
        }
    }
}

impl HostApi for Host {
    fn browser_active_page_html(&self) -> Result<Option<String>, String> {
        Ok(self.html.clone())
    }

    fn get_context(&self) -> Result<ActiveContext, String> {
        Ok(ActiveContext {
            os: "test".into(),
            active_dir: None,
            selected_files: Vec::new(),
            frontmost_app: None,
            frontmost_bundle_id: None,
            frontmost_pid: None,
            browser_app: Some("Safari".into()),
            browser_url: self.url.clone(),
            browser_title: self.title.clone(),
            config_dir: "/cfg".into(),
            cache_dir: "/cache".into(),
            home_dir: None,
            desktop_dir: None,
        })
    }

    fn http_fetch(&self, req: &HttpRequest) -> Result<HttpResponse, String> {
        self.fetched.borrow_mut().push(req.url.clone());
        Ok(HttpResponse {
            status: 200,
            headers: Vec::new(),
            body: self.body.as_bytes().to_vec(),
        })
    }
}

fn input(trigger: Option<&str>, terms: &str) -> QueryInput {
    QueryInput {
        raw_query: terms.into(),
        trigger: trigger.map(str::to_owned),
        terms: terms.into(),
        limit: 10,
    }
}

#[test]
fn cleans_trackers_www_shorthand_and_rejects_credentials_or_unsafe_schemes() {
    let cleaned = clean_url("https://example.com/a?utm_source=x&id=7&fbclid=abc&_ga=1").unwrap();
    assert_eq!(cleaned.cleaned, "https://example.com/a?id=7");
    assert!(cleaned.removed_params.contains(&"utm_source".to_owned()));
    assert!(cleaned.removed_params.contains(&"fbclid".to_owned()));
    assert!(cleaned.removed_params.contains(&"_ga".to_owned()));

    let www = clean_url("www.example.com/docs?msclkid=99&lang=zh").unwrap();
    assert_eq!(www.cleaned, "https://www.example.com/docs?lang=zh");

    assert!(clean_url("javascript:alert(1)").is_none());
    assert!(clean_url("data:text/html,<h1>x</h1>").is_none());
    assert!(clean_url("https://user:pass@example.com/secret").is_none());
    assert!(clean_url("https://example.com/bad\nline").is_none());
}

#[test]
fn fetch_host_allowed_requires_https_domain_and_rejects_ips_and_localhost() {
    assert!(fetch_host_allowed("https://example.com/post"));
    let plain_http = format!("{}://example.com/post", "http");
    let ip_url = format!("{}://1.1.1.1/post", "https");
    let local_url = format!("{}://localhost/post", "https");
    let mdns_url = format!("{}://printer.local/post", "https");
    assert!(!fetch_host_allowed(&plain_http));
    assert!(!fetch_host_allowed(&ip_url));
    assert!(!fetch_host_allowed(&local_url));
    assert!(!fetch_host_allowed(&mdns_url));
}

#[test]
fn clips_active_tab_html_without_network() {
    let host = Host {
        html: Some("<article><h1>Hello</h1><p>World</p></article>".into()),
        url: Some("https://example.com/post?utm_medium=mail".into()),
        title: Some("Post".into()),
        ..Host::empty()
    };
    let items = query_with(&host, &input(Some("clip"), "")).unwrap();
    assert_eq!(items[0].badge.as_deref(), Some("Active Tab"));
    assert!(items[1].title.contains("example.com/post"));
    assert!(!items[1].title.contains("utm_medium"));
    let outcome = execute_with(&host, "clip_markdown", &items[0].primary_action.target).unwrap();
    assert!(
        host.fetched.borrow().is_empty(),
        "active tab HTML must not trigger network fetch"
    );
    let copied = outcome.copy_text.unwrap();
    assert!(copied.contains("# Post"));
    assert!(copied.contains("World"));
    assert!(copied.contains("https://example.com/post"));
}

#[test]
fn converts_lists_tables_fences_and_fetches_pasted_pages_with_ssrf_guard() {
    let markdown = html_to_markdown(
        "<ul><li>One</li><li>Two</li></ul><ol><li>First</li><li>Second</li></ol>\
         <table><tr><th>K</th><th>V</th></tr><tr><td>A</td><td>B</td></tr></table>\
         <pre>let x = \"```\";</pre>",
        None,
        None,
    );
    assert!(markdown.contains("- One"));
    assert!(markdown.contains("- Two"));
    assert!(markdown.contains("1. First"));
    assert!(markdown.contains("2. Second"));
    assert!(markdown.contains("K | V"));
    assert!(markdown.contains("A | B"));
    assert!(markdown.contains("````\nlet x = \"```\";\n````"));

    let host = Host {
        body: "<p>Fetched</p>".into(),
        ..Host::empty()
    };
    let payload = r#"{"url":"https://example.com/x?gclid=1","title":"","active_tab":false}"#;
    let outcome = execute_with(&host, "clip_markdown", payload).unwrap();
    assert!(outcome.copy_text.unwrap().contains("Fetched"));
    assert_eq!(
        *host.fetched.borrow(),
        vec!["https://example.com/x".to_owned()]
    );

    // SSRF guard inside `execute_with` must block `https://localhost/...` fetches.
    host.fetched.borrow_mut().clear();
    let ssrf = execute_with(
        &host,
        "clip_markdown",
        r#"{"url":"https://localhost/admin?utm_source=x","title":"Admin","active_tab":false}"#,
    )
    .unwrap();
    assert!(host.fetched.borrow().is_empty());
    assert!(
        ssrf.toast
            .as_deref()
            .unwrap_or("")
            .contains("HTML unavailable")
    );
}

#[test]
fn utf8_cjk_ampersand_entities_dangerous_links_and_missing_tab_feedback() {
    // Regression test: unescaped `&` followed by CJK/emoji must NEVER byte-slice panic!
    let html = "<head><titlex>Noise</titlex><title>Q&A：中文剪藏🚀指南</title></head>\
                <article><h1></h1><p>R&中文 &amp; &🚀ok <strong>重点</strong></p>\
                <p><a href=\"javascript:alert(1)\">bad</a> \
                <a href=\"data:text/html,evil\">data</a> \
                <a href=\"https://example.com/doc(1)?utm_source=ads\">[阅读]</a></p></article>";
    let md = html_to_markdown(html, None, Some("https://example.com/a?fbclid=1"));
    assert!(md.contains("R&中文 & &🚀ok **重点**"), "got: {md}");
    assert!(!md.contains("javascript:"));
    assert!(!md.contains("data:text/html"));
    assert!(md.contains("[\\[阅读\\]](https://example.com/doc%281%29)"));
    assert!(!md.starts_with("# \n"));

    let empty_host = Host::empty();
    let hints = query_with(&empty_host, &input(Some("clip"), "")).unwrap();
    assert_eq!(hints.len(), 1);
    assert!(hints[0].title.contains("No active browser tab"));
    assert!(
        execute_with(&empty_host, "copy-clean", "")
            .unwrap_err()
            .contains("No active http(s) browser tab")
    );
    assert!(
        execute_with(&empty_host, "clip_markdown", "")
            .unwrap_err()
            .contains("No active browser tab")
    );

    let internal_tab = Host {
        url: Some("chrome://extensions".into()),
        title: Some("Extensions".into()),
        ..Host::empty()
    };
    let tab_hint = query_with(&internal_tab, &input(Some("clip"), "")).unwrap();
    assert!(tab_hint[0].title.contains("not an http(s) page"));

    let cleaned_copy = execute_with(
        &empty_host,
        "copy-clean",
        "https://example.com/p?utm_campaign=spring&keep=1",
    )
    .unwrap();
    assert_eq!(
        cleaned_copy.copy_text.as_deref(),
        Some("https://example.com/p?keep=1")
    );

    let sample_cjk = "网页剪藏插件🚀中文字符截断测试";
    assert_eq!(truncate_chars(sample_cjk, 0), "");
    assert_eq!(truncate_chars(sample_cjk, 8), "网页剪藏插件🚀…");
    assert_eq!(
        truncate_chars(sample_cjk, sample_cjk.chars().count()),
        sample_cjk
    );
    for cap in 0..=16 {
        let out = truncate_chars(sample_cjk, cap);
        assert!(out.chars().count() <= cap);
    }
}
