use super::items::{CaseAction as ItemAction, case_items, run_execute, run_query};
use super::tokenize::tokenize;

fn titles(text: &str) -> Vec<String> {
    case_items(text)
        .into_iter()
        .map(|item| item.title)
        .collect()
}

#[test]
fn splits_acronyms_digits_and_separators() {
    assert_eq!(tokenize("HTTPServer"), vec!["http", "server"]);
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
    for sample in ["", "   ", "---", "/._"] {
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
fn query_respects_trigger_and_execute_rejects_unknown_actions() {
    let items = run_query(Some("case"), "HTTPServer", false);
    assert_eq!(items.len(), 9);
    assert!(
        items
            .iter()
            .all(|item| item.id.starts_with("case-converter:"))
    );

    assert!(run_query(None, "HTTPServer", false).is_empty());

    let err = run_execute("nope", false).unwrap_err();
    assert!(err.contains("unsupported case action"));
}
