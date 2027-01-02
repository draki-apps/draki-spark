use std::collections::HashMap;

use super::*;

#[test]
fn expands_placeholders_without_eating_datetime_or_reexpanding_user_values() {
    let expanded = expand_tokens(
        "{datetime} {date} {time} {uuid}",
        "2023-11-14",
        "22:13:20",
        "2023-11-14 22:13:20",
        "11111111-1111-4111-8111-111111111111",
    );
    assert_eq!(
        expanded,
        "2023-11-14 22:13:20 2023-11-14 22:13:20 11111111-1111-4111-8111-111111111111"
    );

    let mut values = HashMap::new();
    values.insert(1, "literal {clipboard} token".to_owned());
    let safe = render_snippet_with_values("Say $1", &values, Some("SECRET_CLIPBOARD"));
    assert_eq!(safe, "Say literal {clipboard} token");
}

#[test]
fn parses_sorts_and_dedupes_interactive_placeholders() {
    let placeholders = parse_snippet_placeholders(
        r"Hello ${1:Name}, welcome back ${1:Other} $2 ${3} ${0:cursor} $0 \$1",
    );
    assert_eq!(
        placeholders,
        vec![
            SnippetPlaceholder {
                index: 1,
                label: "Name".to_owned(),
                default_value: "Name".to_owned(),
            },
            SnippetPlaceholder {
                index: 2,
                label: "Field 2".to_owned(),
                default_value: String::new(),
            },
            SnippetPlaceholder {
                index: 3,
                label: "Field 3".to_owned(),
                default_value: String::new(),
            },
        ]
    );
    let upgraded = parse_snippet_placeholders("$1 then ${1:Later} and ${10:Ten}");
    assert_eq!(upgraded[0].default_value, "Later");
    assert_eq!(upgraded[1].index, 10);
    assert!(!has_snippet_placeholders("plain {date} $0 ${0}"));
    assert!(!has_snippet_placeholders(r"cost \$1"));
    assert!(has_snippet_placeholders("${2}"));
    assert!(has_snippet_placeholders("$1"));
}

#[test]
fn renders_values_defaults_cursor_escapes_and_live_tokens() {
    let mut values = HashMap::new();
    values.insert(1, "Ada".to_owned());
    let rendered = render_snippet_with_values(
        r"Hello ${1:Name}, welcome back ${1:Name}!$0 {clipboard} {date} \$",
        &values,
        Some("pb"),
    );
    assert!(
        rendered.starts_with("Hello Ada, welcome back Ada! pb "),
        "{rendered}"
    );
    assert!(rendered.ends_with(" $"), "{rendered}");
    assert!(!rendered.contains("$0"), "{rendered}");
    assert!(!rendered.contains("{clipboard}"), "{rendered}");
    assert!(!rendered.contains("{date}"), "{rendered}");
    let date = rendered.trim_end().rsplit(' ').nth(1).unwrap_or("");
    assert_eq!(date.len(), 10, "{rendered}");
    assert_eq!(date.as_bytes()[4], b'-');
    assert_eq!(
        render_snippet_with_values("${1:A} ${1:B} $2", &HashMap::new(), None),
        "A B "
    );
    assert_eq!(
        render_snippet_with_values("${1:A} ${1:B}", &HashMap::from([(1, "A".to_owned())]), None),
        "A A"
    );
    assert_eq!(
        render_snippet_with_values("[{clipboard}]", &HashMap::new(), None),
        "[]"
    );
    assert_eq!(
        render_snippet_with_values(r"\$1", &HashMap::new(), None),
        "$1"
    );
}
