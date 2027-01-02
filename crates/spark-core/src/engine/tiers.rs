//! Unified 7-tier priority ladder for global launcher search.
//!
//! Each tier sits at least `10_000` points apart so provider sub-scores (`0..=2_000`)
//! cannot bleed across intent boundaries. Only an explicit 2-consecutive-launch user
//! Keyword Latch (`GLOBAL_LATCH_TIER_JUMP`) can override the default hierarchy.

use std::borrow::Cow;
use std::collections::HashSet;

use super::{MAX_LOCAL_QUERY_BYTES, clamp_query_utf8};
use crate::model::{ItemAction, ItemKind, NamedAction, SearchItem};
use crate::pinyin::{MatchClass, MatchMode};

pub(super) const TIER_EXACT_TRIGGER: i64 = 90_000;
pub(super) const TIER_STRUCTURED_INTENT: i64 = 80_000;
pub(super) const TIER_EXACT_APP: i64 = 70_000;
pub(super) const TIER_PREFIX_APP_OR_TRIGGER: i64 = 60_000;
pub(super) const TIER_FUZZY_APP_AND_SYSTEM: i64 = 45_000;
pub(super) const TIER_PASSIVE_PLUGIN: i64 = 30_000;
pub(super) const TIER_GLOBAL_FILE: i64 = 10_000;
pub(super) const TIER_WEB_FALLBACK: i64 = 1_000;

/// Extra latch boost applied in global search on top of `rank_items_smart`'s 5_000
/// so an item with `>= 2` consecutive launches reliably leads the global ladder.
pub(super) const GLOBAL_LATCH_TIER_JUMP: i64 = 65_000;

const MAX_SUB_SCORE: i64 = 2_000;
const MAX_DIRECT_URL_BYTES: usize = 4_096;

/// If `query` is a bare URL (`http://`, `https://`, or `www.`), builds a direct Open URL row.
pub(super) fn direct_url_item(query: &str) -> Option<SearchItem> {
    let url = parse_bare_url(query)?;
    let host = url::Url::parse(&url)
        .ok()
        .and_then(|parsed| parsed.host_str().map(ToOwned::to_owned))
        .unwrap_or_else(|| url.clone());
    Some(SearchItem {
        id: format!("direct-url:{url}"),
        title: format!("Open {host}"),
        subtitle: url.clone(),
        kind: ItemKind::WebSearch,
        icon_key: "globe".to_string(),
        path: None,
        preview_text: None,
        badge: Some("URL".to_string()),
        autocomplete: None,
        score: 800,
        primary_action: ItemAction::OpenUrl { url: url.clone() },
        secondary_actions: vec![
            NamedAction::new(
                "copy-url",
                "Copy URL",
                "⌘C",
                ItemAction::CopyText { text: url },
            )
            .with_icon("copy"),
        ],
        control: None,
    })
}

/// Re-scores all global search results onto the unified 7-tier ladder.
pub(super) fn apply_global_tiers(
    items: &mut [SearchItem],
    query_terms: &str,
    latched_id: Option<&str>,
    exact_ql_snip_ids: &HashSet<String>,
) {
    let trimmed = clamp_query_utf8(query_terms.trim(), MAX_LOCAL_QUERY_BYTES).trim();
    let lower = cow_lowercase(trimmed);
    let is_url = parse_bare_url(query_terms).is_some();
    for item in items.iter_mut() {
        let mut tiered = classify_global_score(item, trimmed, &lower, is_url, exact_ql_snip_ids);
        if latched_id == Some(item.id.as_str()) {
            tiered = tiered.saturating_add(GLOBAL_LATCH_TIER_JUMP);
        }
        item.score = tiered;
    }
}

pub(super) fn demote_global_file_score(score: i64) -> i64 {
    score.clamp(0, 8_000) / 10
}

fn classify_global_score(
    item: &SearchItem,
    trimmed: &str,
    lower: &str,
    is_url: bool,
    exact_ql_snip_ids: &HashSet<String>,
) -> i64 {
    let sub = clamp_sub_score(item.score);
    if item.id.starts_with("direct-url:") {
        return TIER_STRUCTURED_INTENT + 6_000;
    }
    if item.id.starts_with("plugin-entry:") {
        return classify_plugin_entry(item, lower);
    }
    if item.icon_key == "qrcode" {
        return if is_url {
            TIER_STRUCTURED_INTENT + 300
        } else {
            TIER_EXACT_TRIGGER + 500
        };
    }
    match item.kind {
        ItemKind::Calculator => TIER_STRUCTURED_INTENT + 900,
        ItemKind::Application => classify_app(item, trimmed, lower, sub),
        ItemKind::SystemSetting => TIER_FUZZY_APP_AND_SYSTEM + sub,
        ItemKind::SystemCommand => classify_system_command(item, trimmed, lower, sub),
        ItemKind::Plugin => {
            classify_plugin_item(item, trimmed, lower, is_url, sub, exact_ql_snip_ids)
        }
        ItemKind::File | ItemKind::Directory => {
            TIER_GLOBAL_FILE + demote_global_file_score(item.score)
        }
        ItemKind::WebSearch => TIER_WEB_FALLBACK + item.score.clamp(0, 5_000),
        ItemKind::Clipboard => TIER_PASSIVE_PLUGIN + sub,
    }
}

fn classify_plugin_entry(item: &SearchItem, lower: &str) -> i64 {
    let trigger = item.badge.as_deref().unwrap_or("").trim();
    if !trigger.is_empty() && trigger.eq_ignore_ascii_case(lower) {
        TIER_EXACT_TRIGGER + 800
    } else if !trigger.is_empty() && starts_with_ignore_ascii_case(trigger, lower) {
        let tightness =
            300 - i64::try_from(trigger.len().saturating_sub(lower.len())).unwrap_or(0) * 20;
        TIER_PREFIX_APP_OR_TRIGGER + tightness.clamp(0, 300)
    } else {
        TIER_PASSIVE_PLUGIN + 400
    }
}

fn classify_app(item: &SearchItem, trimmed: &str, lower: &str, sub: i64) -> i64 {
    let title = item.title.trim();
    if title.eq_ignore_ascii_case(trimmed) {
        return TIER_EXACT_APP + sub;
    }
    let prefix_hit = starts_with_case_folded(title, lower);
    let pinyin_strong = !prefix_hit
        && (!lower.is_ascii() || lower.len() >= 2)
        && matches!(
            crate::pinyin::match_name(title, lower, MatchMode::Browse),
            Some(MatchClass::ExactPrefix | MatchClass::FullPinyin | MatchClass::Initials)
        );
    // `apps::rank` grants >= 950 bonus for Pinyin keyword/title hits or camelCase acronyms.
    let keyword_pinyin_or_acronym = item.score >= 950;
    if prefix_hit
        || keyword_pinyin_or_acronym
        || pinyin_strong
        || crate::apps::AppIndex::matches_camel_acronym(title, trimmed)
    {
        return TIER_PREFIX_APP_OR_TRIGGER + 200 + sub;
    }
    TIER_FUZZY_APP_AND_SYSTEM + sub
}

fn classify_system_command(item: &SearchItem, trimmed: &str, lower: &str, sub: i64) -> i64 {
    let cmd_id = item.id.strip_prefix("system:").unwrap_or("");
    if !cmd_id.is_empty() && cmd_id.eq_ignore_ascii_case(lower) {
        TIER_EXACT_TRIGGER + 700
    } else if item.title.trim().eq_ignore_ascii_case(trimmed) {
        TIER_EXACT_APP + sub
    } else {
        TIER_FUZZY_APP_AND_SYSTEM + sub
    }
}

fn classify_plugin_item(
    item: &SearchItem,
    trimmed: &str,
    lower: &str,
    is_url: bool,
    sub: i64,
    exact_ql_snip_ids: &HashSet<String>,
) -> i64 {
    if is_url && item.id.starts_with("web-clipper:") {
        let bonus = if item.id.contains("clean") { 500 } else { 200 };
        return TIER_STRUCTURED_INTENT + bonus;
    }
    if item
        .badge
        .as_deref()
        .is_some_and(|badge| badge.starts_with("Current Site"))
    {
        return TIER_STRUCTURED_INTENT + 600 + (sub / 4);
    }
    if item.id.starts_with("color-picker:")
        && (trimmed.starts_with('#')
            || lower.starts_with("0x")
            || lower.starts_with("rgb(")
            || lower.starts_with("hsl("))
    {
        return TIER_STRUCTURED_INTENT + 700;
    }
    if item.id.starts_with("jwt-cert:")
        && (trimmed.starts_with("eyJ") || trimmed.starts_with("-----BEGIN"))
    {
        return TIER_STRUCTURED_INTENT + 700;
    }
    if is_exact_quicklink_or_snippet(item, trimmed, exact_ql_snip_ids) {
        return TIER_PREFIX_APP_OR_TRIGGER + 500 + sub;
    }
    TIER_PASSIVE_PLUGIN + sub
}

fn is_exact_quicklink_or_snippet(
    item: &SearchItem,
    trimmed: &str,
    exact_ql_snip_ids: &HashSet<String>,
) -> bool {
    if trimmed.is_empty() {
        return false;
    }
    if exact_ql_snip_ids.contains(&item.id) {
        return true;
    }
    let first_token = trimmed.split_whitespace().next().unwrap_or(trimmed);
    if let Some(slug) = item.id.strip_prefix("ql:") {
        if slug.eq_ignore_ascii_case(trimmed) || item.score >= 9_000 {
            return true;
        }
        if let Some(badge) = item.badge.as_deref().map(str::trim)
            && !badge.is_empty()
            && !badge.eq_ignore_ascii_case("Link")
            && (badge.eq_ignore_ascii_case(trimmed) || badge.eq_ignore_ascii_case(first_token))
        {
            return true;
        }
    }
    if let Some(slug) = item.id.strip_prefix("snippets:") {
        if slug.eq_ignore_ascii_case(trimmed) || item.title.trim().eq_ignore_ascii_case(trimmed) {
            return true;
        }
        if let Some(badge) = item.badge.as_deref().map(str::trim)
            && !badge.is_empty()
            && !badge.eq_ignore_ascii_case("Snippet")
            && !badge.eq_ignore_ascii_case("Fill…")
            && badge.eq_ignore_ascii_case(trimmed)
        {
            return true;
        }
    }
    false
}

fn clamp_sub_score(raw: i64) -> i64 {
    if raw <= 0 {
        return 0;
    }
    if raw <= MAX_SUB_SCORE {
        raw
    } else {
        1_000 + ((raw - 1_000) / 20).clamp(0, 1_000)
    }
}

#[inline]
fn starts_with_ignore_ascii_case(haystack: &str, prefix: &str) -> bool {
    haystack.len() >= prefix.len()
        && haystack.as_bytes()[..prefix.len()].eq_ignore_ascii_case(prefix.as_bytes())
}

#[inline]
fn cow_lowercase(s: &str) -> Cow<'_, str> {
    if s.is_ascii() {
        if s.bytes().any(|b| b.is_ascii_uppercase()) {
            Cow::Owned(s.to_ascii_lowercase())
        } else {
            Cow::Borrowed(s)
        }
    } else if s.chars().any(char::is_uppercase) {
        Cow::Owned(s.to_lowercase())
    } else {
        Cow::Borrowed(s)
    }
}

#[inline]
fn starts_with_case_folded(title: &str, lower_query: &str) -> bool {
    if lower_query.is_empty() {
        return true;
    }
    if title.is_ascii() && lower_query.is_ascii() {
        return starts_with_ignore_ascii_case(title, lower_query);
    }
    let mut title_lower = title.chars().flat_map(char::to_lowercase);
    for q_ch in lower_query.chars() {
        if title_lower.next() != Some(q_ch) {
            return false;
        }
    }
    true
}

pub(super) fn parse_bare_url(query: &str) -> Option<String> {
    let trimmed = query.trim();
    if trimmed.is_empty()
        || trimmed.len() > MAX_DIRECT_URL_BYTES
        || (!starts_with_ignore_ascii_case(trimmed, "https://")
            && !starts_with_ignore_ascii_case(trimmed, "http://")
            && !starts_with_ignore_ascii_case(trimmed, "www."))
        || trimmed.chars().any(char::is_whitespace)
    {
        return None;
    }
    let candidate = if starts_with_ignore_ascii_case(trimmed, "www.") {
        format!("https://{trimmed}")
    } else {
        trimmed.to_owned()
    };
    let parsed = url::Url::parse(&candidate).ok()?;
    let host = parsed.host_str()?;
    if host.eq_ignore_ascii_case("localhost") || host.contains('.') {
        Some(candidate)
    } else {
        None
    }
}
