use super::hits::{build_translate_hits, usage_hits};
use super::parse::{parse_dictionary, translation_from_http};
use super::query::{
    TranslateAction, TranslateHit, dictionary_url, mymemory_url, parse_translate_query,
    wants_dictionary,
};

wit_bindgen::generate!({
    path: "../../crates/spark-plugin-host/wit",
    world: "spark-plugin",
});

use draki::spark_plugin::host;
use draki::spark_plugin::types::{ActionKind, HttpHeader, HttpRequest, ItemAction};

struct TranslatePlugin;

fn copy_action(id: &str, label: &str, hint: &str, text: &str) -> ItemAction {
    ItemAction {
        id: id.into(),
        label: label.into(),
        shortcut_hint: hint.into(),
        kind: ActionKind::CopyText,
        target: text.into(),
    }
}

fn open_action(url: &str) -> ItemAction {
    ItemAction {
        id: "open".into(),
        label: "Open".into(),
        shortcut_hint: "↩".into(),
        kind: ActionKind::OpenUrl,
        target: url.into(),
    }
}

fn to_item(hit: TranslateHit) -> ResultItem {
    let (primary, secondary) = match hit.action {
        TranslateAction::Copy(text) => {
            let secondary = hit
                .source_copy
                .map(|source| vec![copy_action("copy-source", "Copy Source", "⌘C", &source)])
                .unwrap_or_default();
            (copy_action("copy", "Copy", "↩", &text), secondary)
        }
        TranslateAction::OpenUrl(url) => (open_action(&url), Vec::new()),
    };
    ResultItem {
        id: hit.id,
        title: hit.title,
        subtitle: hit.subtitle,
        icon_key: "globe".into(),
        badge: hit.badge,
        path: None,
        preview_text: hit.preview,
        autocomplete: None,
        score: hit.score,
        primary_action: primary,
        secondary_actions: secondary,
    }
}

fn http_get(url: &str) -> HttpRequest {
    HttpRequest {
        method: "GET".into(),
        url: url.into(),
        headers: vec![
            HttpHeader {
                name: "Accept".into(),
                value: "application/json".into(),
            },
            HttpHeader {
                name: "User-Agent".into(),
                value: "draki-spark/0.1".into(),
            },
        ],
        body: None,
        timeout_ms: Some(2_500),
    }
}

impl Guest for TranslatePlugin {
    fn info() -> PluginInfo {
        PluginInfo {
            id: "translate".into(),
            name: "Translate".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            description: "Translate between English and Chinese with dictionary lookups".into(),
            default_trigger: "tr".into(),
            icon_key: "globe".into(),
            accent_hex: "#10B981".into(),
            placeholder: "Text to translate, or en:ja hello".into(),
        }
    }

    fn query(input: QueryInput) -> Result<Vec<ResultItem>, String> {
        if host::is_canceled() {
            return Ok(Vec::new());
        }
        let Some(request) = parse_translate_query(&input.terms) else {
            return Ok(usage_hits().into_iter().map(to_item).collect());
        };
        let response = host::http_fetch(&http_get(&mymemory_url(&request)));
        if host::is_canceled() {
            return Ok(Vec::new());
        }
        let (translation, fetch_error) = match response {
            Ok(response) => match translation_from_http(response.status, &response.body) {
                Ok(parsed) => (Some(parsed), None),
                Err(err) => {
                    host::log(
                        "warn",
                        &format!("mymemory status {}: {err}", response.status),
                    );
                    (None, Some(err))
                }
            },
            Err(err) => {
                host::log("warn", &format!("mymemory fetch failed: {err}"));
                (None, Some(err))
            }
        };
        if host::is_canceled() {
            return Ok(Vec::new());
        }
        let glosses = if translation.as_ref().is_some_and(|item| !item.warning)
            && wants_dictionary(&request)
        {
            let response = host::http_fetch(&http_get(&dictionary_url(&request.text)));
            if host::is_canceled() {
                return Ok(Vec::new());
            }
            match response {
                Ok(response) if response.status == 200 => {
                    parse_dictionary(&response.body).unwrap_or_default()
                }
                Ok(response) => {
                    host::log("warn", &format!("dictionary status {}", response.status));
                    Vec::new()
                }
                Err(err) => {
                    host::log("warn", &format!("dictionary fetch failed: {err}"));
                    Vec::new()
                }
            }
        } else {
            Vec::new()
        };
        if host::is_canceled() {
            return Ok(Vec::new());
        }
        Ok(build_translate_hits(
            &request,
            translation.as_ref(),
            &glosses,
            fetch_error.as_deref(),
            input.limit,
        )
        .into_iter()
        .map(to_item)
        .collect())
    }

    fn execute(action_id: String, _payload: String) -> Result<ActionOutcome, String> {
        Err(format!("unsupported action `{action_id}`"))
    }
}

export!(TranslatePlugin);
