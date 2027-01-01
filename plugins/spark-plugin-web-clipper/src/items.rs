//! Clip queries and Markdown copy actions.

use serde::Deserialize;
use spark_plugin_guest::{
    ActionOutcome, HostApi, HttpRequest, QueryInput, ResultItem, action_copy, action_exec,
};

use super::clean::{clean_url, fetch_host_allowed};
use super::markdown::{cap_html, extract_title, html_to_markdown};

const KEYWORDS: &[&str] = &[
    "clean url",
    "strip tracking",
    "去追踪",
    "干净链接",
    "净化链接",
    "剪藏",
    "clip page",
    "markdown clip",
    "复制md",
    "网页转markdown",
];

#[derive(Debug, Deserialize)]
struct ClipPayload {
    url: String,
    title: String,
    active_tab: bool,
}

pub fn query_with(host: &impl HostApi, input: &QueryInput) -> Result<Vec<ResultItem>, String> {
    if host.is_canceled() {
        return Ok(Vec::new());
    }
    let trigger = input.trigger.as_deref().unwrap_or("");
    let triggered = trigger.eq_ignore_ascii_case("clip");
    if !trigger.is_empty() && !triggered {
        return Ok(Vec::new());
    }
    let text = input.terms.trim();
    if !triggered && !matches_global(text) {
        return Ok(Vec::new());
    }
    if let Some(url) = scheme_token(text) {
        return Ok(match clean_url(url) {
            Some(cleaned) => target_items(&cleaned.cleaned, "", false, &cleaned.removed_params),
            None => vec![hint("Not an http(s) URL", url)],
        });
    }
    if let Ok(context) = host.get_context()
        && let Some(url) = context.browser_url.as_deref()
        && let Some(cleaned) = clean_url(url)
    {
        let title = context.browser_title.unwrap_or_default();
        return Ok(target_items(
            &cleaned.cleaned,
            &title,
            true,
            &cleaned.removed_params,
        ));
    }
    if triggered || query_has_keyword(text) {
        return Ok(vec![hint(
            "Clip the active tab or paste a URL",
            "Tracking parameters are stripped before the page becomes Markdown.",
        )]);
    }
    Ok(Vec::new())
}

pub fn execute_with(
    host: &impl HostApi,
    action_id: &str,
    payload: &str,
) -> Result<ActionOutcome, String> {
    if host.is_canceled() {
        return Err("cancelled".to_owned());
    }
    if action_id == "copy-clean" {
        return Ok(copy_outcome(payload, "Copied clean URL"));
    }
    if action_id != "clip_markdown" {
        return Err(format!("unsupported web-clipper action `{action_id}`"));
    }
    let request: ClipPayload =
        serde_json::from_str(payload).map_err(|_| "invalid clip payload".to_owned())?;
    let cleaned =
        clean_url(&request.url).ok_or_else(|| "clip target must be an http(s) URL".to_owned())?;
    let html = if request.active_tab {
        host.browser_active_page_html()?.unwrap_or_default()
    } else if fetch_host_allowed(&cleaned.cleaned) {
        fetch_html(host, &cleaned.cleaned)?
    } else {
        String::new()
    };
    if host.is_canceled() {
        return Err("cancelled".to_owned());
    }
    let page_title = extract_title(&html).unwrap_or_default();
    let title = if !request.title.trim().is_empty() {
        request.title
    } else {
        page_title
    };
    let markdown = html_to_markdown(cap_html(&html), Some(title.trim()), Some(&cleaned.cleaned));
    Ok(copy_outcome(&markdown, "Copied Markdown"))
}

fn fetch_html(host: &impl HostApi, url: &str) -> Result<String, String> {
    let response = host.http_fetch(&HttpRequest {
        method: "GET".into(),
        url: url.into(),
        headers: Vec::new(),
        body: None,
        timeout_ms: Some(8_000),
    })?;
    if !(200..300).contains(&response.status) {
        return Ok(String::new());
    }
    Ok(String::from_utf8_lossy(&response.body).into_owned())
}

fn target_items(url: &str, title: &str, active: bool, removed: &[String]) -> Vec<ResultItem> {
    let removed_text = if removed.is_empty() {
        "No tracking parameters".to_owned()
    } else {
        format!("Removed {}", removed.join(", "))
    };
    let payload = serde_json::json!({
        "url": url,
        "title": title,
        "active_tab": active,
    })
    .to_string();
    let heading = if title.trim().is_empty() {
        "Clip page as Markdown".to_owned()
    } else {
        title.trim().to_owned()
    };
    vec![
        row(
            "web-clipper:clip",
            heading,
            &format!("{url} · {removed_text}"),
            Some(if active { "Active Tab" } else { "URL" }.to_owned()),
            1_600,
            action_exec("clip_markdown", "Clip Markdown", payload),
        ),
        row(
            "web-clipper:clean",
            url.to_owned(),
            &removed_text,
            Some("Clean URL".to_owned()),
            1_500,
            action_exec("copy-clean", "Copy Clean URL", url),
        ),
    ]
}

fn hint(title: &str, subtitle: &str) -> ResultItem {
    row(
        "web-clipper:hint",
        title.to_owned(),
        subtitle,
        Some("Clip".to_owned()),
        1,
        action_copy("copy", title),
    )
}

fn row(
    id: &str,
    title: String,
    subtitle: &str,
    badge: Option<String>,
    score: i64,
    primary: spark_plugin_guest::ItemAction,
) -> ResultItem {
    ResultItem {
        id: id.into(),
        title,
        subtitle: subtitle.into(),
        icon_key: "globe".into(),
        badge,
        path: None,
        preview_text: None,
        autocomplete: None,
        score,
        primary_action: primary,
        secondary_actions: Vec::new(),
        control: None,
    }
}

fn copy_outcome(text: &str, toast: &str) -> ActionOutcome {
    ActionOutcome {
        close_launcher: false,
        toast: Some(toast.into()),
        copy_text: Some(text.into()),
        open_url: None,
        replace_query: None,
        refresh_results: false,
    }
}

fn matches_global(query: &str) -> bool {
    query_has_keyword(query) || scheme_token(query).is_some_and(|url| clean_url(url).is_some())
}

fn query_has_keyword(query: &str) -> bool {
    let folded = query.to_ascii_lowercase();
    KEYWORDS.iter().any(|keyword| folded.contains(keyword))
}

fn scheme_token(text: &str) -> Option<&str> {
    let token = text
        .trim()
        .trim_matches(|ch| matches!(ch, '<' | '>' | '"' | '\''));
    let lower = token.to_ascii_lowercase();
    (lower.starts_with("http://") || lower.starts_with("https://")).then_some(token)
}
