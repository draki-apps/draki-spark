use spark_plugin_guest::{ActiveContext, ExecRequest, ExecResponse, HostApi, QueryInput};

use super::r#match::{
    DOMAIN_BOOST, EXACT_HOST_BOOST, HostMatch, best_uri_match, boosted_score, parse_active_http_url,
};

struct BwHost {
    status: String,
    items: String,
}

impl HostApi for BwHost {
    fn get_context(&self) -> Result<ActiveContext, String> {
        Ok(ActiveContext {
            os: "macos".into(),
            active_dir: None,
            selected_files: Vec::new(),
            frontmost_app: None,
            frontmost_bundle_id: None,
            frontmost_pid: None,
            browser_app: Some("Safari".into()),
            browser_url: Some("https://login.github.com/session".into()),
            browser_title: None,
            config_dir: "/cfg".into(),
            cache_dir: "/cache".into(),
            home_dir: None,
            desktop_dir: None,
        })
    }
    fn exec_command(&self, req: &ExecRequest) -> Result<ExecResponse, String> {
        let stdout = if req.args.first().map(String::as_str) == Some("status") {
            self.status.as_bytes().to_vec()
        } else {
            self.items.as_bytes().to_vec()
        };
        Ok(ExecResponse {
            exit_code: 0,
            stdout,
            stderr: Vec::new(),
        })
    }
}

#[test]
fn domain_match_adds_three_thousand_and_exact_adds_thirty_five_hundred() {
    let active = parse_active_http_url("https://login.github.com/session").unwrap();
    let exact = best_uri_match(&["https://login.github.com".into()], &active);
    assert_eq!(exact, Some(HostMatch::Exact));
    assert_eq!(
        boosted_score(Some(10), exact, false),
        Some(10 + EXACT_HOST_BOOST)
    );
    let domain = best_uri_match(&["github.com".into()], &active);
    assert_eq!(domain, Some(HostMatch::Domain));
    assert_eq!(boosted_score(None, domain, true), Some(DOMAIN_BOOST));
}

#[test]
fn rows_badge_the_current_site_without_a_password() {
    let host = BwHost {
        status: r#"{"status":"unlocked"}"#.into(),
        items: r#"[{"id":"abc","type":1,"name":"GitHub","login":{"username":"ada","password":"s3cret","uris":[{"uri":"https://github.com"}]}}]"#.into(),
    };
    let items = super::guest::query_with(
        &host,
        &QueryInput {
            raw_query: "bw".into(),
            trigger: Some("bw".into()),
            terms: "".into(),
            limit: 8,
        },
    )
    .unwrap();
    assert_eq!(items[0].badge.as_deref(), Some("Current Site"));
    assert!(items[0].score >= DOMAIN_BOOST);
    let blob = format!(
        "{} {} {:?}",
        items[0].title, items[0].subtitle, items[0].preview_text
    );
    assert!(!blob.contains("s3cret"));
}
