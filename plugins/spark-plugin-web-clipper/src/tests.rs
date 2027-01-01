use spark_plugin_guest::{ActiveContext, HostApi, HttpRequest, HttpResponse, QueryInput};

use super::clean::{clean_url, fetch_host_allowed};
use super::items::{execute_with, query_with};
use super::markdown::html_to_markdown;

struct Host {
    html: Option<String>,
    url: Option<String>,
    title: Option<String>,
    body: String,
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

    fn http_fetch(&self, _req: &HttpRequest) -> Result<HttpResponse, String> {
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
fn cleans_trackers_and_keeps_content_keys() {
    let cleaned = clean_url("https://example.com/a?utm_source=x&id=7&fbclid=abc").unwrap();
    assert_eq!(cleaned.cleaned, "https://example.com/a?id=7");
    assert!(cleaned.removed_params.contains(&"utm_source".to_owned()));
    assert!(cleaned.removed_params.contains(&"fbclid".to_owned()));
}

#[test]
fn fetch_host_allowed_requires_https_domain_and_rejects_ips_and_localhost() {
    assert!(fetch_host_allowed("https://example.com/post"));
    let plain_http = format!("{}://example.com/post", "http");
    let ip_url = format!("{}://1.1.1.1/post", "https");
    let local_url = format!("{}://localhost/post", "https");
    assert!(!fetch_host_allowed(&plain_http));
    assert!(!fetch_host_allowed(&ip_url));
    assert!(!fetch_host_allowed(&local_url));
}

#[test]
fn clips_active_tab_html_without_network() {
    let host = Host {
        html: Some("<article><h1>Hello</h1><p>World</p></article>".into()),
        url: Some("https://example.com/post?utm_medium=mail".into()),
        title: Some("Post".into()),
        body: String::new(),
    };
    let items = query_with(&host, &input(Some("clip"), "")).unwrap();
    assert_eq!(items[0].badge.as_deref(), Some("Active Tab"));
    assert!(items[1].title.contains("example.com/post"));
    assert!(!items[1].title.contains("utm_medium"));
    let outcome = execute_with(&host, "clip_markdown", &items[0].primary_action.target).unwrap();
    let copied = outcome.copy_text.unwrap();
    assert!(copied.contains("# Post"));
    assert!(copied.contains("World"));
    assert!(copied.contains("https://example.com/post"));
}

#[test]
fn converts_lists_and_fetches_pasted_pages() {
    let markdown = html_to_markdown("<ul><li>One</li><li>Two</li></ul>", None, None);
    assert!(markdown.contains("- One"));
    assert!(markdown.contains("- Two"));
    let host = Host {
        html: None,
        url: None,
        title: None,
        body: "<p>Fetched</p>".into(),
    };
    let payload = r#"{"url":"https://example.com/x?gclid=1","title":"","active_tab":false}"#;
    let outcome = execute_with(&host, "clip_markdown", payload).unwrap();
    assert!(outcome.copy_text.unwrap().contains("Fetched"));
}
