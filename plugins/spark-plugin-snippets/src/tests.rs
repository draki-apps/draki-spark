use std::collections::HashMap;

use spark_plugin_guest::{ActionKind, ActiveContext, HostApi, QueryInput};

use super::items::{execute_with, query_with};
use super::template::{has_placeholders, parse_placeholders, render, render_tokens, uuid_v4};

struct Host {
    bytes: Result<Vec<u8>, String>,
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
        self.bytes.clone()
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
fn parses_named_placeholders_and_matches_host_backslash_escape_rules() {
    let body = r"Hello ${1:Name} at {date} ${2} \$1 ${3:a{b}\$c}$0";
    let fields = parse_placeholders(body);
    assert_eq!(fields.len(), 3);
    assert_eq!(fields[0].label, "Name");
    assert_eq!(fields[1].label, "Field 2");
    assert_eq!(fields[2].default_value, "a{b}$c");
    assert!(has_placeholders(body));
    assert!(!has_placeholders(r"cost \$1 and {date} {uuid} $0 ${0}"));

    let rendered = render(body, &Default::default(), "2026-05-01", "09:30:00");
    assert_eq!(rendered, "Hello Name at 2026-05-01  $1 a{b}$c");

    let tokens = render_tokens(
        r"[{clipboard}] {datetime} {uuid} \$9",
        &HashMap::new(),
        "2026-05-01",
        "09:30:00",
        "2026-05-01 09:30:00",
        "11111111-1111-4111-8111-111111111111",
        Some("clip"),
    );
    assert_eq!(
        tokens,
        "[clip] 2026-05-01 09:30:00 11111111-1111-4111-8111-111111111111 $9"
    );
    assert_eq!(
        render_tokens(
            "[{clipboard}]",
            &HashMap::new(),
            "2026-05-01",
            "09:30:00",
            "2026-05-01 09:30:00",
            "",
            None,
        ),
        "[]"
    );
}

#[test]
fn default_uuid_and_clipboard_snippets_expand_cleanly() {
    let first = uuid_v4(1_700_000_000_000);
    let second = uuid_v4(1_700_000_000_000);
    assert_eq!(first.len(), 36);
    assert_eq!(first.as_bytes()[14], b'4');
    assert!(matches!(first.as_bytes()[19], b'8' | b'9' | b'a' | b'b'));
    assert_ne!(first, second);

    let host = Host {
        bytes: Err("missing".into()),
        now: 1_700_000_000_000,
    };
    let items = query_with(&host, &input("uuid")).unwrap();
    let uuid_item = items
        .iter()
        .find(|item| item.id == "snippets:uuid")
        .expect("default UUID snippet");
    assert_eq!(uuid_item.badge.as_deref(), Some("Snippet"));
    assert_eq!(uuid_item.primary_action.kind, ActionKind::PasteText);
    assert_eq!(uuid_item.primary_action.target.len(), 36);
    assert!(!uuid_item.primary_action.target.contains("{uuid}"));
}

#[test]
fn fill_action_routes_and_escaped_dollar_stays_direct_paste() {
    let json = br#"{"snippets":[
        {"id":"greet","name":"Greet","keywords":["hi"],"body":"Hi ${1:Ada} on {date}"},
        {"id":"price","name":"Price","keywords":["cost"],"body":"Total: \\$100 {clipboard}"}
    ]}"#;
    let host = Host {
        bytes: Ok(json.to_vec()),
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

    let escaped = query_with(&host, &input("price")).unwrap();
    assert_eq!(escaped[0].badge.as_deref(), Some("Snippet"));
    assert_eq!(escaped[0].primary_action.kind, ActionKind::PasteText);
    assert_eq!(escaped[0].primary_action.target, "Total: $100 ");
}
