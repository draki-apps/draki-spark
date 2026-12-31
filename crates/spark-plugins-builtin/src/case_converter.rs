//! Convert text between common identifier case styles.

use spark_core::{ItemAction, ItemKind, PluginActionOutcome, QueryContext, SearchItem};
use tokio_util::sync::CancellationToken;

use crate::util::{self, BuiltinPlugin, ItemDraft};

pub(crate) const META: util::PluginMeta = util::PluginMeta {
    id: "case-converter",
    name: "Case Converter",
    description: "Convert text between identifier case styles",
    trigger: "case",
    icon_key: "code",
    accent_hex: "#06B6D4",
    category: "Developer",
    placeholder: "Type text to convert case (e.g. helloWorld)",
    debounce_ms: 0,
};

#[derive(Clone, Default)]
pub(crate) struct CaseConverterPlugin;

impl CaseConverterPlugin {
    pub(crate) fn new() -> Self {
        Self
    }

    pub(crate) async fn run_query(
        &self,
        ctx: &QueryContext,
        cancel: &CancellationToken,
    ) -> Vec<SearchItem> {
        if cancel.is_cancelled() {
            return Vec::new();
        }
        let triggered = util::normalized_trigger(ctx)
            .is_some_and(|trigger| trigger.eq_ignore_ascii_case(META.trigger));
        if !triggered {
            return Vec::new();
        }
        case_items(util::search_text(ctx))
    }

    pub(crate) async fn run_execute(
        &self,
        action_id: &str,
        _payload: &str,
        cancel: &CancellationToken,
    ) -> anyhow::Result<PluginActionOutcome> {
        if cancel.is_cancelled() {
            anyhow::bail!("cancelled");
        }
        anyhow::bail!("unsupported case action `{action_id}`")
    }
}

impl BuiltinPlugin for CaseConverterPlugin {
    fn meta(&self) -> &'static util::PluginMeta {
        &META
    }

    fn query<'a>(
        &'a self,
        ctx: &'a QueryContext,
        cancel: &'a CancellationToken,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Vec<SearchItem>> + Send + 'a>> {
        util::box_future(self.run_query(ctx, cancel))
    }

    fn execute<'a>(
        &'a self,
        action_id: &'a str,
        payload: &'a str,
        cancel: &'a CancellationToken,
    ) -> std::pin::Pin<
        Box<dyn std::future::Future<Output = anyhow::Result<PluginActionOutcome>> + Send + 'a>,
    > {
        util::box_future(self.run_execute(action_id, payload, cancel))
    }
}

pub(crate) fn tokenize(input: &str) -> Vec<String> {
    let chars: Vec<(usize, char)> = input.char_indices().collect();
    let mut tokens = Vec::new();
    let mut index = 0;
    while index < chars.len() {
        if !is_word_char(chars[index].1) {
            index += 1;
            continue;
        }
        let start = chars[index].0;
        let mut end = index + 1;
        while end < chars.len() && is_word_char(chars[end].1) {
            let prev = chars[end - 1].1;
            let curr = chars[end].1;
            let next = chars.get(end + 1).map(|pair| pair.1);
            if splits_before(prev, curr, next) {
                break;
            }
            end += 1;
        }
        let end_byte = chars.get(end).map(|pair| pair.0).unwrap_or(input.len());
        let token = input[start..end_byte].to_ascii_lowercase();
        if !token.is_empty() {
            tokens.push(token);
        }
        index = end;
    }
    tokens
}

fn is_word_char(ch: char) -> bool {
    ch.is_ascii_alphanumeric()
}

fn splits_before(prev: char, curr: char, next: Option<char>) -> bool {
    let lower_or_digit_to_upper =
        (prev.is_ascii_lowercase() || prev.is_ascii_digit()) && curr.is_ascii_uppercase();
    let acronym_to_word = prev.is_ascii_uppercase()
        && curr.is_ascii_uppercase()
        && next.is_some_and(|ch| ch.is_ascii_lowercase());
    lower_or_digit_to_upper || acronym_to_word
}

struct Style {
    key: &'static str,
    subtitle: &'static str,
    badge: &'static str,
    text: String,
}

fn styles(words: &[String]) -> Vec<Style> {
    let parts: Vec<&str> = words.iter().map(String::as_str).collect();
    vec![
        Style {
            key: "camel",
            subtitle: "camelCase",
            badge: "camel",
            text: camel(&parts),
        },
        Style {
            key: "snake",
            subtitle: "snake_case",
            badge: "snake",
            text: parts.join("_"),
        },
        Style {
            key: "pascal",
            subtitle: "PascalCase",
            badge: "pascal",
            text: parts.iter().map(|word| capitalize(word)).collect(),
        },
        Style {
            key: "kebab",
            subtitle: "kebab-case",
            badge: "kebab",
            text: parts.join("-"),
        },
        Style {
            key: "scream",
            subtitle: "SCREAMING_SNAKE_CASE",
            badge: "scream",
            text: parts
                .iter()
                .map(|word| word.to_ascii_uppercase())
                .collect::<Vec<_>>()
                .join("_"),
        },
        Style {
            key: "title",
            subtitle: "Title Case",
            badge: "title",
            text: parts
                .iter()
                .map(|word| capitalize(word))
                .collect::<Vec<_>>()
                .join(" "),
        },
        Style {
            key: "dot",
            subtitle: "dot.case",
            badge: "dot",
            text: parts.join("."),
        },
        Style {
            key: "lower",
            subtitle: "lowercase",
            badge: "lower",
            text: parts.join(" "),
        },
        Style {
            key: "upper",
            subtitle: "UPPERCASE",
            badge: "upper",
            text: parts
                .iter()
                .map(|word| word.to_ascii_uppercase())
                .collect::<Vec<_>>()
                .join(" "),
        },
    ]
}

fn camel(words: &[&str]) -> String {
    let mut out = String::new();
    for (index, word) in words.iter().enumerate() {
        if index == 0 {
            out.push_str(&word.to_ascii_lowercase());
        } else {
            out.push_str(&capitalize(word));
        }
    }
    out
}

fn capitalize(word: &str) -> String {
    let mut chars = word.chars();
    let Some(first) = chars.next() else {
        return String::new();
    };
    let mut out = String::new();
    out.extend(first.to_uppercase());
    out.extend(chars.flat_map(|ch| ch.to_lowercase()));
    out
}

pub(crate) fn case_items(text: &str) -> Vec<SearchItem> {
    let words = tokenize(text);
    if words.is_empty() {
        return vec![hint_item()];
    }
    let mut seen = std::collections::HashSet::new();
    let mut items = Vec::new();
    for (index, style) in styles(&words).into_iter().enumerate() {
        if !seen.insert(style.text.clone()) {
            continue;
        }
        let text = style.text;
        items.push(util::draft_item(ItemDraft {
            id: format!("case-converter:{}", style.key),
            title: text.clone(),
            subtitle: style.subtitle.to_owned(),
            kind: ItemKind::Plugin,
            icon_key: "code".to_owned(),
            path: None,
            preview_text: Some(text.clone()),
            badge: Some(style.badge.to_owned()),
            score: 1_000 - index as i64 * 10,
            primary: ItemAction::CopyText { text },
            secondary: Vec::new(),
        }));
    }
    items
}

fn hint_item() -> SearchItem {
    util::draft_item(ItemDraft {
        id: "case-converter:hint".to_owned(),
        title: "Type text to convert case".to_owned(),
        subtitle: "Try helloWorld, my_var, or HTTP-Server".to_owned(),
        kind: ItemKind::Plugin,
        icon_key: "code".to_owned(),
        path: None,
        preview_text: None,
        badge: Some(format!("{} ", META.trigger)),
        score: 1,
        primary: ItemAction::CompleteQuery {
            query: format!("{} ", META.trigger),
        },
        secondary: Vec::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ctx(terms: &str) -> QueryContext {
        QueryContext {
            generation: 1,
            raw_query: if terms.is_empty() {
                "case".to_owned()
            } else {
                format!("case {terms}")
            },
            trigger: Some("case".to_owned()),
            terms: terms.to_owned(),
            limit: 50,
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

    #[tokio::test]
    async fn query_respects_trigger_and_execute_rejects_unknown_actions() {
        let plugin = CaseConverterPlugin::new();
        let items = plugin
            .run_query(&ctx("HTTPServer"), &CancellationToken::new())
            .await;
        assert_eq!(items.len(), 9);
        assert!(
            items
                .iter()
                .all(|item| item.id.starts_with("case-converter:"))
        );

        let mut global = ctx("HTTPServer");
        global.trigger = None;
        global.raw_query = "HTTPServer".to_owned();
        assert!(
            plugin
                .run_query(&global, &CancellationToken::new())
                .await
                .is_empty()
        );

        let err = plugin
            .run_execute("nope", "", &CancellationToken::new())
            .await
            .unwrap_err();
        assert!(err.to_string().contains("unsupported case action"));
    }
}
