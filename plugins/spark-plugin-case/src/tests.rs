use spark_plugin_guest::{HostApi, QueryInput};

use super::guest::{execute_with, query_with};
use super::items::{CaseAction as ItemAction, case_items, run_execute, run_query};
use super::tokenize::tokenize;

struct TestHost {
    canceled: bool,
}

impl HostApi for TestHost {
    fn is_canceled(&self) -> bool {
        self.canceled
    }
}

fn titles(text: &str) -> Vec<String> {
    case_items(text)
        .into_iter()
        .map(|item| item.title)
        .collect()
}

#[test]
fn splits_acronyms_digits_and_separators() {
    assert_eq!(tokenize("HTTPServer"), vec!["http", "server"]);
    assert_eq!(tokenize("HTTPSConnection"), vec!["https", "connection"]);
    assert_eq!(tokenize("XMLHttpRequest"), vec!["xml", "http", "request"]);
    assert_eq!(tokenize("myVar2Name"), vec!["my", "var2", "name"]);
    assert_eq!(
        tokenize("hello-world_test.case/path"),
        vec!["hello", "world", "test", "case", "path"]
    );
    assert_eq!(
        tokenize("parseHTTPServerResponse"),
        vec!["parse", "http", "server", "response"]
    );
    assert_eq!(tokenize("getURLPath"), vec!["get", "url", "path"]);
    assert_eq!(tokenize("innerHTML"), vec!["inner", "html"]);
}

#[test]
fn preserves_unicode_words_and_cases_accurately() {
    assert_eq!(tokenize("caféBar"), vec!["café", "bar"]);
    assert_eq!(tokenize("überDriver"), vec!["über", "driver"]);
    assert_eq!(tokenize("ПриветМир"), vec!["привет", "мир"]);
    assert_eq!(tokenize("中文CaseName"), vec!["中文", "case", "name"]);

    let items = case_items("caféBar");
    let map: Vec<_> = items
        .iter()
        .map(|item| (item.subtitle.as_str(), item.title.as_str()))
        .collect();
    assert!(map.contains(&("snake_case", "café_bar")));
    assert!(map.contains(&("PascalCase", "CaféBar")));
    assert!(map.contains(&("SCREAMING_SNAKE_CASE", "CAFÉ_BAR")));
    assert!(map.contains(&("UPPERCASE", "CAFÉ BAR")));
}

#[test]
fn emits_common_styles_and_keeps_input_equal_camel_case() {
    let items = case_items("HTTPServer");
    let pairs: Vec<_> = items
        .iter()
        .map(|item| (item.subtitle.as_str(), item.title.as_str()))
        .collect();
    assert_eq!(
        pairs,
        [
            ("camelCase", "httpServer"),
            ("snake_case", "http_server"),
            ("PascalCase", "HttpServer"),
            ("kebab-case", "http-server"),
            ("SCREAMING_SNAKE_CASE", "HTTP_SERVER"),
            ("Title Case", "Http Server"),
            ("dot.case", "http.server"),
            ("lowercase", "http server"),
            ("UPPERCASE", "HTTP SERVER"),
        ]
    );
    assert!(items.iter().all(|item| matches!(
        &item.primary_action,
        ItemAction::CopyText { text } if text == &item.title
    )));
    assert_eq!(items[0].badge.as_deref(), Some("camel"));

    let same = case_items("myVar2Name");
    assert!(
        same.iter()
            .any(|item| item.subtitle == "camelCase" && item.title == "myVar2Name")
    );
    assert_eq!(
        same.iter()
            .map(|item| item.title.as_str())
            .collect::<Vec<_>>(),
        [
            "myVar2Name",
            "my_var2_name",
            "MyVar2Name",
            "my-var2-name",
            "MY_VAR2_NAME",
            "My Var2 Name",
            "my.var2.name",
            "my var2 name",
            "MY VAR2 NAME",
        ]
    );
}

#[test]
fn dedupes_identical_styles_but_keeps_a_single_word() {
    assert_eq!(titles("hello"), vec!["hello", "Hello", "HELLO"]);
    let items = case_items("hello");
    assert_eq!(items[0].subtitle, "camelCase");
    assert_eq!(items[1].subtitle, "PascalCase");
    assert_eq!(items[2].subtitle, "SCREAMING_SNAKE_CASE");
    assert!(items[0].score > items[1].score && items[1].score > items[2].score);
}

#[test]
fn empty_input_is_a_usage_hint() {
    for sample in ["", "   ", "---", "/._", "🚀✨"] {
        let items = case_items(sample);
        assert_eq!(items.len(), 1, "{sample}");
        assert_eq!(items[0].title, "Type text to convert case");
        assert!(items[0].subtitle.contains("helloWorld"));
        assert!(matches!(
            &items[0].primary_action,
            ItemAction::CompleteQuery { query } if query == "case "
        ));
    }
}

#[test]
fn query_and_guest_respect_trigger_limit_and_cancellation() {
    let items = run_query(Some("case"), "HTTPSConnection", false);
    assert_eq!(items.len(), 9);
    assert_eq!(items[1].title, "https_connection");
    assert!(
        items
            .iter()
            .all(|item| item.id.starts_with("case-converter:"))
    );

    assert!(run_query(None, "HTTPServer", false).is_empty());

    let host = TestHost { canceled: false };
    let untriggered = query_with(
        &host,
        QueryInput {
            raw_query: "HTTPSConnection".into(),
            trigger: None,
            terms: "HTTPSConnection".into(),
            limit: 10,
        },
    )
    .unwrap();
    assert!(untriggered.is_empty());

    let limited = query_with(
        &host,
        QueryInput {
            raw_query: "case HTTPSConnection".into(),
            trigger: Some("case".into()),
            terms: "HTTPSConnection".into(),
            limit: 3,
        },
    )
    .unwrap();
    assert_eq!(limited.len(), 3);
    assert_eq!(limited[0].title, "httpsConnection");
    assert_eq!(limited[1].title, "https_connection");
    assert_eq!(limited[2].title, "HttpsConnection");

    let canceled_host = TestHost { canceled: true };
    let canceled = query_with(
        &canceled_host,
        QueryInput {
            raw_query: "case HTTPSConnection".into(),
            trigger: Some("case".into()),
            terms: "HTTPSConnection".into(),
            limit: 10,
        },
    )
    .unwrap();
    assert!(canceled.is_empty());
    assert_eq!(
        execute_with(&canceled_host, "copy").unwrap_err(),
        "cancelled"
    );

    let err = run_execute("nope", false).unwrap_err();
    assert!(err.contains("unsupported case action"));
    let guest_err = execute_with(&host, "nope").unwrap_err();
    assert!(guest_err.contains("unsupported case action"));
}
