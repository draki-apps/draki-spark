//! Clip queries and Markdown copy actions.

use serde::Deserialize;
use spark_plugin_guest::{
    ActionOutcome, HostApi, HttpRequest, QueryInput, ResultItem, action_copy, action_exec,
};

use super::clean::{clean_url, fetch_host_allowed};
use super::markdown::{cap_html, extract_title, html_to_markdown};
use super::text::{sanitize_title, truncate_chars};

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
    #[serde(default)]
    title: String,
    #[serde(default)]
    active_tab: bool,
}

pub fn query_with(host: &impl HostApi, input: &QueryInput) -> Result<Vec<ResultItem>, String> {
    if host.is_canceled() {
        return Ok(Vec::new());
    }
    let trigger = input.trigger.as_deref().unwrap_or("").trim();
    let triggered = trigger.eq_ignore_ascii_case("clip");
    if !trigger.is_empty() && !triggered {
        return Ok(Vec::new());
    }
    let text = if !input.terms.trim().is_empty() {
        input.terms.trim()
    } else if !triggered {
        input.raw_query.trim()
    } else {
        ""
    };
    if !triggered && !matches_global(text) {
        return Ok(Vec::new());
    }
    if let Some(url) = url_candidate(text) {
        return Ok(match clean_url(url) {
            Some(cleaned) => target_items(&cleaned.cleaned, "", false, &cleaned.removed_params),
            None => vec![hint(
                "Not a valid http(s) URL",
                &format!(
                    "Paste an http:// or https:// web URL (got `{}`)",
                    truncate_chars(url, 96)
                ),
            )],
        });
    }
    let mut non_http_tab_url: Option<String> = None;
    if let Ok(context) = host.get_context()
        && let Some(raw_url) = context
            .browser_url
            .as_deref()
            .map(str::trim)
            .filter(|u| !u.is_empty())
    {
        if let Some(cleaned) = clean_url(raw_url) {
            let title = context.browser_title.unwrap_or_default();
            return Ok(target_items(
                &cleaned.cleaned,
                &title,
                true,
                &cleaned.removed_params,
            ));
        }
        non_http_tab_url = Some(raw_url.to_owned());
    }
    if triggered || query_has_keyword(text) {
        if let Some(tab_url) = non_http_tab_url {
            return Ok(vec![hint(
                "Active browser tab is not an http(s) page",
                &format!(
                    "Open an http(s) page or paste a URL after `clip` (current tab: {}).",
                    truncate_chars(&tab_url, 80)
                ),
            )]);
        }
        return Ok(vec![hint(
            "No active browser tab detected — focus a browser tab or paste a URL",
            "Open an http(s) tab in Chrome, Safari, Arc, Brave, Edge, or Firefox, or type `clip https://...`.",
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
        return execute_copy_clean(host, payload);
    }
    if action_id != "clip_markdown" {
        return Err(format!("unsupported web-clipper action `{action_id}`"));
    }
    let request = resolve_clip_request(host, payload)?;
    let cleaned = clean_url(&request.url)
        .ok_or_else(|| "clip target must be a valid http(s) URL".to_owned())?;
    let mut html = if request.active_tab {
        host.browser_active_page_html()
            .ok()
            .flatten()
            .unwrap_or_default()
    } else {
        String::new()
    };
    if html.trim().is_empty() && fetch_host_allowed(&cleaned.cleaned) {
        html = fetch_html(host, &cleaned.cleaned).unwrap_or_default();
    }
    if host.is_canceled() {
        return Err("cancelled".to_owned());
    }
    let page_title = extract_title(&html).unwrap_or_default();
    let title = if !request.title.trim().is_empty() {
        sanitize_title(&request.title, 200)
    } else {
        page_title
    };
    let markdown = html_to_markdown(cap_html(&html), Some(title.trim()), Some(&cleaned.cleaned));
    let toast = if html.trim().is_empty() {
        "Page HTML unavailable — copied clean Markdown link"
    } else {
        "Copied Markdown"
    };
    Ok(copy_outcome(&markdown, toast))
}

fn execute_copy_clean(host: &impl HostApi, payload: &str) -> Result<ActionOutcome, String> {
    let candidate = if !payload.trim().is_empty() {
        payload.trim().to_owned()
    } else {
        host.get_context()
            .ok()
            .and_then(|ctx| ctx.browser_url)
            .unwrap_or_default()
    };
    let cleaned = clean_url(&candidate).ok_or_else(|| {
        "No active http(s) browser tab URL available — focus a browser tab or paste an http(s) URL"
            .to_owned()
    })?;
    Ok(copy_outcome(&cleaned.cleaned, "Copied clean URL"))
}

fn resolve_clip_request(host: &impl HostApi, payload: &str) -> Result<ClipPayload, String> {
    let trimmed = payload.trim();
    if trimmed.starts_with('{') {
        return serde_json::from_str(trimmed).map_err(|_| "invalid clip payload".to_owned());
    }
    if !trimmed.is_empty() {
        return Ok(ClipPayload {
            url: trimmed.to_owned(),
            title: String::new(),
            active_tab: false,
        });
    }
    let ctx = host.get_context().map_err(|_| {
        "No active browser tab detected — focus a browser tab or paste an http(s) URL".to_owned()
    })?;
    let url = ctx
        .browser_url
        .filter(|u| !u.trim().is_empty())
        .ok_or_else(|| {
            "No active browser tab detected — focus a browser tab or paste an http(s) URL"
                .to_owned()
        })?;
    Ok(ClipPayload {
        url,
        title: ctx.browser_title.unwrap_or_default(),
        active_tab: true,
    })
}

fn fetch_html(host: &impl HostApi, url: &str) -> Result<String, String> {
    let response = host.http_fetch(&HttpRequest {
        method: "GET".into(),
        url: url.into(),
        headers: Vec::new(),
        body: None,
        timeout_ms: Some(8_000),
    })?;
    if response.status < 200 || response.status >= 300 {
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
    let safe_title = sanitize_title(title, 160);
    let safe_url_display = truncate_chars(url, 180);
    let payload = serde_json::json!({
        "url": url,
        "title": safe_title,
        "active_tab": active,
    })
    .to_string();
    let heading = if safe_title.is_empty() {
        "Clip page as Markdown".to_owned()
    } else {
        safe_title
    };
    vec![
        row(
            "web-clipper:clip",
            heading,
            &format!("{safe_url_display} · {removed_text}"),
            Some(if active { "Active Tab" } else { "URL" }.to_owned()),
            1_600,
            action_exec("clip_markdown", "Clip Markdown", payload),
        ),
        row(
            "web-clipper:clean",
            safe_url_display,
            &removed_text,
            Some("Clean URL".to_owned()),
            1_500,
            action_exec("copy-clean", "Copy Clean URL", url),
        ),
    ]
}

fn hint(title: &str, subtitle: &str) -> ResultItem {
    let clean_sub = sanitize_title(subtitle, 180);
    row(
        "web-clipper:hint",
        sanitize_title(title, 140),
        &clean_sub,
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
    (starts_with_ascii_ci(token, "http://")
        || starts_with_ascii_ci(token, "https://")
        || starts_with_ascii_ci(token, "www."))
    .then_some(token)
}

fn starts_with_ascii_ci(text: &str, prefix: &str) -> bool {
    text.get(..prefix.len())
        .is_some_and(|head| head.eq_ignore_ascii_case(prefix))
}

fn url_candidate(text: &str) -> Option<&str> {
    if let Some(token) = scheme_token(text) {
        return Some(token);
    }
    let trimmed = text
        .trim()
        .trim_matches(|ch| matches!(ch, '<' | '>' | '"' | '\''));
    if !trimmed.contains(char::is_whitespace) && trimmed.contains("://") {
        return Some(trimmed);
    }
    None
}
