use spark_plugin_guest::{ActionKind, ActiveContext, HostApi, QueryInput};

use super::items::query_with;
use super::store::{expand_home, resolve};

struct Host {
    bytes: Result<Vec<u8>, String>,
    home_dir: Option<String>,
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
            home_dir: self.home_dir.clone(),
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
        None,
    );
    assert_eq!(resolved.value, "https://example.com/search?q=a%20b&raw=a b");
    assert!(!resolved.is_path);
    let bare = resolve("https://example.com/search?q={query}", None, None);
    assert_eq!(bare.value, "https://example.com/search");
}

#[test]
fn expands_tilde_quicklinks_across_posix_and_windows_homes() {
    assert_eq!(expand_home("~", Some("/opt/ada/")), "/opt/ada");
    assert_eq!(
        expand_home("~/Documents/Notes", Some("/opt/ada")),
        "/opt/ada/Documents/Notes"
    );
    assert_eq!(
        expand_home(r"~\Documents\Notes", Some(r"C:\Profile\ada")),
        r"C:\Profile\ada\Documents\Notes"
    );
    assert_eq!(
        expand_home("~other/Documents", Some("/opt/ada")),
        "~other/Documents"
    );

    let bare_home = resolve("~/Notes/{raw_query}", None, Some("/opt/ada"));
    assert!(bare_home.is_path);
    assert_eq!(bare_home.value, "/opt/ada/Notes/");

    let host = Host {
        bytes: Ok(br#"{"quicklinks":[
            {"id":"notes","name":"Notes","keyword":"note","url_template":"~/Notes/{raw_query}.md"},
            {"id":"docs","name":"Docs","keyword":"docs","url_template":"~/Documents"}
        ]}"#
        .to_vec()),
        home_dir: Some("/opt/ada".into()),
    };

    let parameterized = query_with(&host, &input("note daily")).unwrap();
    assert_eq!(parameterized.len(), 1);
    assert_eq!(parameterized[0].primary_action.kind, ActionKind::OpenPath);
    assert_eq!(
        parameterized[0].primary_action.target,
        "/opt/ada/Notes/daily.md"
    );
    assert_eq!(
        parameterized[0].path.as_deref(),
        Some("/opt/ada/Notes/daily.md")
    );

    let direct = query_with(&host, &input("docs")).unwrap();
    assert_eq!(direct[0].primary_action.kind, ActionKind::OpenPath);
    assert_eq!(direct[0].primary_action.target, "/opt/ada/Documents");
}

#[test]
fn reads_config_and_matches_keyword() {
    let host = Host {
        bytes: Ok(br#"{"quicklinks":[{"id":"gh","name":"GitHub","keyword":"gh","url_template":"https://github.com/search?q={query}"}]}"#.to_vec()),
        home_dir: None,
    };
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
        home_dir: None,
    };
    let items = query_with(&host, &input("")).unwrap();
    assert!(items.iter().any(|item| item.title == "Crates.io"));
}

#[test]
fn blocks_dangerous_url_schemes_by_falling_back_to_copy() {
    let js = format!("{}\t{}:alert(1)", "JaVa", "ScRiPt");
    let vb = format!("{}:msgbox(1)", "vbscript");
    let json = serde_json::json!({
        "quicklinks": [
            {"id": "js", "name": "JS", "keyword": "js", "url_template": js},
            {"id": "vb", "name": "VB", "keyword": "vb", "url_template": vb},
        ]
    });
    let host = Host {
        bytes: Ok(serde_json::to_vec(&json).unwrap()),
        home_dir: None,
    };
    let items = query_with(&host, &input("")).unwrap();
    assert_eq!(items.len(), 2);
    for item in items {
        assert_eq!(
            item.primary_action.kind,
            ActionKind::CopyText,
            "dangerous quicklink {} must not open as URL",
            item.id
        );
    }
}
