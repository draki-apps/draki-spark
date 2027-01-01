use spark_plugin_guest::{
    ActionKind, BrowserTab, ResultItem, action_exec, fuzzy_score, item_action,
};

use serde_json::Value;

const FRONTMOST_BOOST: i64 = 2_000;
const GLOBAL: &[&str] = &["标签页", "标签", "切换标签", "tabs", "open tabs"];

pub(crate) struct FocusTarget {
    pub browser: String,
    pub window_index: u32,
    pub tab_index: u32,
}

pub(crate) fn accepted(trigger: Option<&str>, terms: &str) -> bool {
    match named(trigger) {
        Some(trigger) => trigger.eq_ignore_ascii_case("tab"),
        None => {
            let text = terms.trim();
            text.is_empty() || is_global(text)
        }
    }
}

pub(crate) fn query_text(trigger: Option<&str>, terms: &str) -> String {
    if named(trigger).is_some() {
        return terms.trim().to_owned();
    }
    let text = terms.trim();
    if is_global(text) {
        String::new()
    } else {
        text.to_owned()
    }
}

pub(crate) fn rank_tabs(
    tabs: &[BrowserTab],
    query: &str,
    frontmost: Option<&str>,
    limit: u32,
) -> Vec<ResultItem> {
    let mut items = Vec::new();
    for tab in tabs {
        let domain = tab_domain(&tab.url);
        let label = browser_label(&tab.browser);
        let Some(matched) = fuzzy_score(query, &[&tab.title, &tab.url, &domain, label]) else {
            continue;
        };
        items.push(tab_item(tab, boost(matched, &tab.browser, frontmost)));
    }
    sort_limit(items, limit)
}

pub(crate) fn decode_focus(payload: &str) -> Option<FocusTarget> {
    let value: Value = serde_json::from_str(payload).ok()?;
    let browser = value.get("browser")?.as_str()?.trim().to_owned();
    let window_index = u32::try_from(value.get("window_index")?.as_u64()?).ok()?;
    let tab_index = u32::try_from(value.get("tab_index")?.as_u64()?).ok()?;
    if browser.is_empty() || window_index == 0 || tab_index == 0 {
        return None;
    }
    Some(FocusTarget {
        browser,
        window_index,
        tab_index,
    })
}

pub(crate) fn browser_label(browser: &str) -> &str {
    match browser {
        "com.google.Chrome" => "Chrome",
        "company.thebrowser.Browser" => "Arc",
        "com.brave.Browser" => "Brave",
        "com.microsoft.edgemac" => "Edge",
        "com.vivaldi.Vivaldi" => "Vivaldi",
        "com.apple.Safari" => "Safari",
        "org.mozilla.firefox" => "Firefox",
        other => other,
    }
}

fn named(trigger: Option<&str>) -> Option<&str> {
    trigger.map(str::trim).filter(|value| !value.is_empty())
}

fn is_global(query: &str) -> bool {
    let normalized = query.trim().to_ascii_lowercase();
    !normalized.is_empty() && GLOBAL.iter().any(|candidate| *candidate == normalized)
}

fn boost(score: i64, browser: &str, frontmost: Option<&str>) -> i64 {
    match frontmost.map(str::trim).filter(|value| !value.is_empty()) {
        Some(frontmost) if browser.eq_ignore_ascii_case(frontmost) => {
            score.saturating_add(FRONTMOST_BOOST)
        }
        _ => score,
    }
}

fn tab_domain(url: &str) -> String {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    rest.split(['/', '?', '#']).next().unwrap_or("").to_owned()
}

fn tab_item(tab: &BrowserTab, score: i64) -> ResultItem {
    let title = if tab.title.trim().is_empty() {
        tab.url.clone()
    } else {
        tab.title.clone()
    };
    let payload = serde_json::json!({
        "browser": tab.browser,
        "window_index": tab.window_index,
        "tab_index": tab.tab_index,
    })
    .to_string();
    let url = tab.url.clone();
    ResultItem {
        id: format!(
            "browser-tabs:{}:{}:{}",
            tab.browser, tab.window_index, tab.tab_index
        ),
        title,
        subtitle: format!("{} · {url}", browser_label(&tab.browser)),
        icon_key: "globe".into(),
        badge: tab.active.then(|| "Active".to_owned()),
        path: None,
        preview_text: Some(url.clone()),
        autocomplete: None,
        score,
        primary_action: action_exec("focus", "Focus Tab", payload),
        secondary_actions: vec![
            item_action(
                "copy-url",
                "Copy URL",
                "⌘C",
                ActionKind::CopyText,
                url.clone(),
            ),
            item_action(
                "show-qr",
                "Show QR Code",
                "",
                ActionKind::CompleteQuery,
                format!("qr {url}"),
            ),
            item_action("open-url", "Open URL", "", ActionKind::OpenUrl, url),
        ],
        control: None,
    }
}

fn sort_limit(mut items: Vec<ResultItem>, limit: u32) -> Vec<ResultItem> {
    items.sort_by(|left, right| {
        right
            .score
            .cmp(&left.score)
            .then_with(|| left.title.cmp(&right.title))
            .then_with(|| left.id.cmp(&right.id))
    });
    if limit > 0 {
        let keep = usize::try_from(limit).unwrap_or(items.len());
        items.truncate(keep);
    }
    items
}
