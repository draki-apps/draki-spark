use serde::Deserialize;
use spark_plugin_guest::{ActionKind, ItemAction};

use crate::ResultItem;
use crate::cache::{CachedHit, HitKind, MAX_CACHED_HITS};
use crate::plan::SearchPlan;

pub(crate) const MAX_TITLE_CHARS: usize = 110;
pub(crate) const MAX_DESC_CHARS: usize = 140;

pub(crate) fn truncate_utf8_chars(text: &str, max_chars: usize) -> String {
    if max_chars == 0 {
        return String::new();
    }
    let keep = max_chars.saturating_sub(1);
    let mut keep_byte = 0_usize;
    for (idx, (byte_idx, _)) in text.char_indices().enumerate() {
        if idx == keep {
            keep_byte = byte_idx;
        }
        if idx == max_chars {
            let prefix = text.get(..keep_byte).unwrap_or("").trim_end();
            let mut out = String::with_capacity(prefix.len() + '…'.len_utf8());
            out.push_str(prefix);
            out.push('…');
            return out;
        }
    }
    text.to_string()
}

pub(crate) fn parse_cached_hits(plan: &SearchPlan, body: &[u8]) -> Option<Vec<CachedHit>> {
    let value: serde_json::Value = serde_json::from_slice(body).ok()?;
    let items = value.get("items")?.as_array()?;
    let issues = matches!(plan, SearchPlan::Issues { .. });
    let mut parsed = Vec::new();
    for item in items.iter().take(MAX_CACHED_HITS) {
        let hit = if issues {
            parse_issue_hit(item)
        } else {
            parse_repo_hit(item)
        };
        if let Some(hit) = hit {
            parsed.push(hit);
        }
    }
    Some(parsed)
}

fn parse_repo_hit(item: &serde_json::Value) -> Option<CachedHit> {
    let hit: RepoHit = serde_json::from_value(item.clone()).ok()?;
    let full_name = hit.full_name.trim().to_string();
    if full_name.is_empty() {
        return None;
    }
    let html_url = hit
        .html_url
        .filter(|url| is_safe_http_url(url))
        .unwrap_or_else(|| format!("https://github.com/{full_name}"));
    let stars = hit.stargazers_count.unwrap_or(0);
    let description = hit
        .description
        .map(|text| one_line(&text))
        .filter(|text| !text.is_empty())
        .map(|text| truncate_utf8_chars(&text, MAX_DESC_CHARS));
    let subtitle = match description.as_deref() {
        Some(text) => format!("★ {stars} · {text}"),
        None => format!("★ {stars}"),
    };
    let language = hit
        .language
        .map(|lang| truncate_utf8_chars(lang.trim(), 32))
        .filter(|text| !text.is_empty());
    let clone_url = hit
        .clone_url
        .filter(|url| is_safe_http_url(url))
        .unwrap_or_else(|| format!("https://github.com/{full_name}.git"));
    Some(CachedHit {
        kind: HitKind::Repo,
        id: format!("repo:{full_name}"),
        title: truncate_utf8_chars(&full_name, MAX_TITLE_CHARS),
        subtitle,
        badge: language,
        preview: description,
        url: html_url,
        clone_url: Some(clone_url),
    })
}

fn parse_issue_hit(item: &serde_json::Value) -> Option<CachedHit> {
    let hit: IssueHit = serde_json::from_value(item.clone()).ok()?;
    let clean_title = one_line(&hit.title);
    if clean_title.is_empty() || !is_safe_http_url(&hit.html_url) {
        return None;
    }
    let state = hit
        .state
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "open".to_string());
    let kind = if hit.pull_request.is_some() {
        HitKind::Pr
    } else {
        HitKind::Issue
    };
    let badge = match kind {
        HitKind::Pr => "PR",
        _ => "Issue",
    };
    Some(CachedHit {
        kind,
        id: format!("issue:{}:{}", hit.number, hit.html_url),
        title: truncate_utf8_chars(&clean_title, MAX_TITLE_CHARS),
        subtitle: format!("#{} · {state}", hit.number),
        badge: Some(badge.to_string()),
        preview: None,
        url: hit.html_url,
        clone_url: None,
    })
}

pub(crate) fn hit_to_result_item(hit: &CachedHit, score: i64) -> ResultItem {
    let (action_id, autocomplete, secondary) = match hit.kind {
        HitKind::Repo => {
            let mut actions = vec![copy_action("copy-url", "Copy URL", &hit.url)];
            if let Some(clone_url) = &hit.clone_url {
                actions.push(copy_action(
                    "copy-clone",
                    "Copy clone command",
                    &format!("git clone {clone_url}"),
                ));
            }
            ("open-repo", Some(format!("gh {}", hit.title)), actions)
        }
        HitKind::Issue | HitKind::Pr => (
            "open-issue",
            None,
            vec![copy_action("copy-url", "Copy URL", &hit.url)],
        ),
    };
    result_item(DraftItem {
        id: hit.id.clone(),
        title: hit.title.clone(),
        subtitle: hit.subtitle.clone(),
        badge: hit.badge.clone(),
        preview_text: hit.preview.clone(),
        autocomplete,
        score,
        primary_action: open_action(action_id, "Open", &hit.url),
        secondary_actions: secondary,
    })
}

pub(crate) fn is_safe_http_url(url: &str) -> bool {
    let trimmed = url.trim();
    (trimmed.starts_with("https://") || trimmed.starts_with("http://"))
        && !trimmed
            .chars()
            .any(|ch| ch.is_control() || ch.is_whitespace())
}

pub(crate) struct DraftItem {
    pub id: String,
    pub title: String,
    pub subtitle: String,
    pub badge: Option<String>,
    pub preview_text: Option<String>,
    pub autocomplete: Option<String>,
    pub score: i64,
    pub primary_action: ItemAction,
    pub secondary_actions: Vec<ItemAction>,
}

pub(crate) fn result_item(draft: DraftItem) -> ResultItem {
    ResultItem {
        id: draft.id,
        title: draft.title,
        subtitle: draft.subtitle,
        icon_key: "github".to_string(),
        badge: draft.badge,
        path: None,
        preview_text: draft.preview_text,
        autocomplete: draft.autocomplete,
        score: draft.score,
        primary_action: draft.primary_action,
        secondary_actions: draft.secondary_actions,
        control: None,
    }
}

pub(crate) fn open_action(id: &str, label: &str, target: &str) -> ItemAction {
    ItemAction {
        id: id.to_string(),
        label: label.to_string(),
        shortcut_hint: String::new(),
        icon_key: None,
        kind: ActionKind::OpenUrl,
        target: target.to_string(),
        app_name: None,
    }
}

pub(crate) fn copy_action(id: &str, label: &str, target: &str) -> ItemAction {
    ItemAction {
        id: id.to_string(),
        label: label.to_string(),
        shortcut_hint: String::new(),
        icon_key: None,
        kind: ActionKind::CopyText,
        target: target.to_string(),
        app_name: None,
    }
}

pub(crate) fn one_line(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for word in text.split_whitespace() {
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(word);
    }
    out
}

pub(crate) fn limit_items(mut items: Vec<ResultItem>, limit: u32) -> Vec<ResultItem> {
    if limit > 0 {
        items.truncate(usize::try_from(limit).unwrap_or(items.len()));
    }
    items
}

#[derive(Deserialize)]
struct RepoHit {
    full_name: String,
    #[serde(default)]
    html_url: Option<String>,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    stargazers_count: Option<u64>,
    #[serde(default)]
    language: Option<String>,
    #[serde(default)]
    clone_url: Option<String>,
}

#[derive(Deserialize)]
struct IssueHit {
    title: String,
    html_url: String,
    #[serde(default)]
    number: u64,
    #[serde(default)]
    state: Option<String>,
    #[serde(default)]
    pull_request: Option<serde_json::Value>,
}
