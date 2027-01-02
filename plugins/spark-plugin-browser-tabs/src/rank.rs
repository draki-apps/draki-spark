use std::collections::HashMap;

use serde_json::Value;
use spark_plugin_guest::{ActionKind, BrowserTab, ResultItem, action_exec, item_action};

use crate::score::{MultiTermScorer, canonical_url, is_http_url};

const FRONTMOST_BOOST: i64 = 2_500;
const ACTIVE_TAB_BOOST: i64 = 300;
const MAX_SCANNED_TABS: usize = 500;
const DEFAULT_LIMIT: usize = 50;
const MAX_LIMIT: usize = 200;
const MAX_TITLE_CHARS: usize = 160;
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
    let deduped = deduplicate_tabs(tabs, frontmost);
    let mut scorer = MultiTermScorer::new(query);
    let mut items = Vec::new();
    for tab in &deduped {
        if !is_safe_browser_id(&tab.browser) || tab.window_index == 0 || tab.tab_index == 0 {
            continue;
        }
        let domain = tab_domain(&tab.url);
        let label = browser_label(&tab.browser);
        let Some(matched) =
            scorer.score_fields(&[(&tab.title, 5), (&domain, 4), (label, 3), (&tab.url, 2)])
        else {
            continue;
        };
        items.push(tab_item(tab, boost(matched, tab, frontmost)));
    }
    sort_limit(items, limit)
}

fn deduplicate_tabs(tabs: &[BrowserTab], frontmost: Option<&str>) -> Vec<BrowserTab> {
    let mut index_by_key: HashMap<String, usize> = HashMap::new();
    let mut out: Vec<BrowserTab> = Vec::new();
    for tab in tabs.iter().take(MAX_SCANNED_TABS) {
        let key = canonical_url(&tab.url).unwrap_or_else(|| {
            format!("raw:{}:{}:{}", tab.browser, tab.window_index, tab.tab_index)
        });
        if let Some(&slot) = index_by_key.get(&key) {
            if tab_priority(tab, frontmost) > tab_priority(&out[slot], frontmost) {
                out[slot] = tab.clone();
            } else if out[slot].title.trim().is_empty() && !tab.title.trim().is_empty() {
                out[slot].title = tab.title.clone();
            }
        } else {
            index_by_key.insert(key, out.len());
            out.push(tab.clone());
        }
    }
    out
}

fn tab_priority(tab: &BrowserTab, frontmost: Option<&str>) -> i64 {
    let is_front = frontmost
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .is_some_and(|f| tab.browser.eq_ignore_ascii_case(f));
    let mut prio = 0_i64;
    if is_front {
        prio += 10;
    }
    if tab.active {
        prio += 5;
    }
    if !tab.title.trim().is_empty() {
        prio += 1;
    }
    prio
}

pub(crate) fn is_safe_browser_id(browser: &str) -> bool {
    !browser.is_empty()
        && browser.len() <= 128
        && !browser.starts_with('-')
        && !browser
            .chars()
            .any(|ch| ch.is_control() || matches!(ch, '\u{2028}' | '\u{2029}'))
}

pub(crate) fn decode_focus(payload: &str) -> Option<FocusTarget> {
    let value: Value = serde_json::from_str(payload).ok()?;
    let browser = value.get("browser")?.as_str()?.trim().to_owned();
    let window_index = u32::try_from(value.get("window_index")?.as_u64()?).ok()?;
    let tab_index = u32::try_from(value.get("tab_index")?.as_u64()?).ok()?;
    if !is_safe_browser_id(&browser) || window_index == 0 || tab_index == 0 {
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

fn boost(score: i64, tab: &BrowserTab, frontmost: Option<&str>) -> i64 {
    let mut out = score;
    if let Some(frontmost) = frontmost.map(str::trim).filter(|value| !value.is_empty())
        && tab.browser.eq_ignore_ascii_case(frontmost)
    {
        out = out.saturating_add(FRONTMOST_BOOST);
    }
    if tab.active {
        out = out.saturating_add(ACTIVE_TAB_BOOST);
    }
    out
}

fn tab_domain(url: &str) -> String {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    rest.split(['/', '?', '#', ':'])
        .next()
        .unwrap_or("")
        .to_owned()
}

pub(crate) fn sanitize_display(text: &str, max_chars: usize) -> String {
    let cleaned: String = text
        .chars()
        .map(|ch| {
            if ch.is_control() || matches!(ch, '\u{2028}' | '\u{2029}') {
                ' '
            } else {
                ch
            }
        })
        .collect();
    let collapsed = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    if max_chars == 0 {
        return String::new();
    }
    if collapsed.chars().count() <= max_chars {
        return collapsed;
    }
    let mut shortened: String = collapsed
        .chars()
        .take(max_chars.saturating_sub(1))
        .collect();
    shortened.push('…');
    shortened
}

fn tab_item(tab: &BrowserTab, score: i64) -> ResultItem {
    let safe_url = sanitize_display(&tab.url, 300);
    let clean_title = sanitize_display(&tab.title, MAX_TITLE_CHARS);
    let title = if clean_title.is_empty() {
        safe_url.clone()
    } else {
        clean_title
    };
    let payload = serde_json::json!({
        "browser": tab.browser,
        "window_index": tab.window_index,
        "tab_index": tab.tab_index,
    })
    .to_string();
    let mut secondary_actions = Vec::new();
    if is_http_url(&tab.url) {
        let url = tab.url.trim().to_owned();
        secondary_actions.push(item_action(
            "copy-url",
            "Copy URL",
            "⌘C",
            ActionKind::CopyText,
            url.clone(),
        ));
        secondary_actions.push(item_action(
            "show-qr",
            "Show QR Code",
            "",
            ActionKind::CompleteQuery,
            format!("qr {url}"),
        ));
        secondary_actions.push(item_action(
            "open-url",
            "Open URL",
            "",
            ActionKind::OpenUrl,
            url,
        ));
    }
    ResultItem {
        id: format!(
            "browser-tabs:{}:{}:{}",
            tab.browser, tab.window_index, tab.tab_index
        ),
        title,
        subtitle: format!("{} · {safe_url}", browser_label(&tab.browser)),
        icon_key: "globe".into(),
        badge: tab.active.then(|| "Active".to_owned()),
        path: None,
        preview_text: Some(safe_url),
        autocomplete: None,
        score,
        primary_action: action_exec("focus", "Focus Tab", payload),
        secondary_actions,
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
    let keep = if limit == 0 {
        DEFAULT_LIMIT
    } else {
        usize::try_from(limit)
            .unwrap_or(DEFAULT_LIMIT)
            .min(MAX_LIMIT)
    };
    items.truncate(keep);
    items
}
