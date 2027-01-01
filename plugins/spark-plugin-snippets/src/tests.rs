use spark_plugin_guest::{ActionKind, ActiveContext, HostApi, QueryInput};

use super::items::{execute_with, query_with};
use super::template::{has_placeholders, parse_placeholders, render};

struct Host {
    bytes: Vec<u8>,
    now: u64,
}

impl HostApi for Host {
    fn now_unix_ms(&self) -> u64 {
        self.now
    }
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
        assert_eq!(path, "/cfg/snippets.json");
        Ok(self.bytes.clone())
    }
}

fn input(terms: &str) -> QueryInput {
    QueryInput {
        raw_query: terms.into(),
        trigger: Some("snip".into()),
        terms: terms.into(),
        limit: 10,
    }
}

#[test]
fn parses_named_placeholders_and_expands_clock() {
    let body = "Hello ${1:Name} at {date} ${2} $$";
    let fields = parse_placeholders(body);
    assert_eq!(fields[0].label, "Name");
    assert_eq!(fields[1].label, "Field 2");
    assert!(has_placeholders(body));
    let rendered = render(body, &Default::default(), "2026-05-01", "09:30:00");
    assert_eq!(rendered, "Hello Name at 2026-05-01  $");
}

#[test]
fn fill_action_routes_and_copies_defaults() {
    let json = br#"{"snippets":[{"id":"greet","name":"Greet","keywords":["hi"],"body":"Hi ${1:Ada} on {date}"}]}"#;
    let host = Host {
        bytes: json.to_vec(),
        now: 1_700_000_000_000,
    };
    let items = query_with(&host, &input("greet")).unwrap();
    assert_eq!(items[0].badge.as_deref(), Some("Fill…"));
    assert_eq!(items[0].primary_action.kind, ActionKind::PluginExecute);
    assert_eq!(items[0].primary_action.id, "fill");
    let outcome = execute_with(&host, "fill", "greet").unwrap();
    assert!(
        outcome
            .copy_text
            .unwrap()
            .starts_with("Hi Ada on 2023-11-14")
    );
    assert!(outcome.close_launcher);
}
