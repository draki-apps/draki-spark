use spark_plugin_guest::{ActionKind, ActiveContext, HostApi, QueryInput};

use super::items::query_with;
use super::store::resolve;

struct Host {
    bytes: Result<Vec<u8>, String>,
}

impl HostApi for Host {
    fn get_context(&self) -> Result<ActiveContext, String> {
        Ok(ActiveContext {
            os: "test".into(),
            active_dir: None,
            selected_files: Vec::new(),
            frontmost_app: None,
            frontmost_bundle_id: None,
            frontmost_pid: None,
            browser_app: None,
            browser_url: None,
            browser_title: None,
            config_dir: "/cfg".into(),
            cache_dir: "/cache".into(),
            home_dir: None,
            desktop_dir: None,
        })
    }

    fn fs_read_bytes(&self, path: &str) -> Result<Vec<u8>, String> {
        assert_eq!(path, "/cfg/quicklinks.json");
        self.bytes.clone()
    }
}

fn input(terms: &str) -> QueryInput {
    QueryInput {
        raw_query: terms.into(),
        trigger: Some("ql".into()),
        terms: terms.into(),
        limit: 10,
    }
}

#[test]
fn expands_query_and_raw_placeholders() {
    let resolved = resolve(
        "https://example.com/search?q={query}&raw={raw_query}",
        Some("a b"),
    );
    assert_eq!(resolved.value, "https://example.com/search?q=a%20b&raw=a b");
    assert!(!resolved.is_path);
    let bare = resolve("https://example.com/search?q={query}", None);
    assert_eq!(bare.value, "https://example.com/search");
}

#[test]
fn reads_config_and_matches_keyword() {
    let host = Host { bytes: Ok(br#"{"quicklinks":[{"id":"gh","name":"GitHub","keyword":"gh","url_template":"https://github.com/search?q={query}"}]}"#.to_vec()) };
    let items = query_with(&host, &input("gh rust")).unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(
        items[0].primary_action.target,
        "https://github.com/search?q=rust"
    );
    assert_eq!(items[0].primary_action.kind, ActionKind::OpenUrl);
    assert_eq!(items[0].secondary_actions[0].kind, ActionKind::CopyText);
}

#[test]
fn falls_back_to_defaults_when_missing() {
    let host = Host {
        bytes: Err("missing".into()),
    };
    let items = query_with(&host, &input("")).unwrap();
    assert!(items.iter().any(|item| item.title == "Crates.io"));
}
