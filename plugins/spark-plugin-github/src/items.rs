use serde::Deserialize;

use crate::plan::{
    SearchPlan, encode_query_component, search_plan, strip_prefix_ignore_ascii_case,
};
use crate::{MAX_RESULTS, ResultItem};
use spark_plugin_guest::{ActionKind, ItemAction};

pub(crate) fn parse_results(terms: &str, body: &[u8]) -> Option<Vec<ResultItem>> {
    let value: serde_json::Value = serde_json::from_slice(body).ok()?;
    let items = value.get("items")?.as_array()?;
    let issues = matches!(search_plan(terms), SearchPlan::Issues { .. });
    let mut parsed = Vec::new();
    for (index, item) in items.iter().take(MAX_RESULTS).enumerate() {
        let result = if issues {
            issue_item(item, index)
        } else {
            repo_item(item, index)
        };
        if let Some(result) = result {
            parsed.push(result);
        }
    }
    Some(parsed)
}

pub(crate) fn repo_item(item: &serde_json::Value, index: usize) -> Option<ResultItem> {
    let hit: RepoHit = serde_json::from_value(item.clone()).ok()?;
    let full_name = hit.full_name;
    if full_name.is_empty() {
        return None;
    }
    let html_url = hit
        .html_url
        .filter(|url| !url.is_empty())
        .unwrap_or_else(|| format!("https://github.com/{full_name}"));
    let stars = hit.stargazers_count.unwrap_or(0);
    let description = hit
        .description
        .map(|text| one_line(&text))
        .filter(|text| !text.is_empty());
    let subtitle = match description.as_deref() {
        Some(text) => format!("★ {stars} · {text}"),
        None => format!("★ {stars}"),
    };
    let language = hit.language.filter(|text| !text.is_empty());
    let clone_url = hit
        .clone_url
        .filter(|url| !url.is_empty())
        .unwrap_or_else(|| format!("https://github.com/{full_name}.git"));
    let score = 2_000 - i64::try_from(index).unwrap_or(0);
    Some(result_item(DraftItem {
        id: format!("repo:{full_name}"),
        title: full_name.clone(),
        subtitle,
        badge: language,
        preview_text: description,
        autocomplete: Some(format!("gh {full_name}")),
        score,
        primary_action: open_action("open-repo", "Open", &html_url),
        secondary_actions: vec![
            copy_action("copy-url", "Copy URL", &html_url),
            copy_action(
                "copy-clone",
                "Copy clone command",
                &format!("git clone {clone_url}"),
            ),
        ],
    }))
}

pub(crate) fn issue_item(item: &serde_json::Value, index: usize) -> Option<ResultItem> {
    let hit: IssueHit = serde_json::from_value(item.clone()).ok()?;
    let title = hit.title;
    let html_url = hit.html_url;
    if title.is_empty() || html_url.is_empty() {
        return None;
    }
    let state = hit
        .state
        .filter(|text| !text.is_empty())
        .unwrap_or_else(|| "open".to_string());
    let badge = if hit.pull_request.is_some() {
        "PR"
    } else {
        "Issue"
    };
    let score = 1_900 - i64::try_from(index).unwrap_or(0);
    Some(result_item(DraftItem {
        id: format!("issue:{}:{html_url}", hit.number),
        title,
        subtitle: format!("#{} · {state}", hit.number),
        badge: Some(badge.to_string()),
        preview_text: None,
        autocomplete: None,
        score,
        primary_action: open_action("open-issue", "Open", &html_url),
        secondary_actions: vec![copy_action("copy-url", "Copy URL", &html_url)],
    }))
}

pub(crate) fn auth_notice_item(token_present: bool, status: u16) -> ResultItem {
    let (title, subtitle) = if token_present {
        (
            format!("GitHub token rejected or rate-limited (HTTP {status})"),
            "Update or clear your GitHub token in Settings → Plugins".to_string(),
        )
    } else {
        (
            format!("GitHub token not set (HTTP {status} rate limit or auth required)"),
            "Save a GitHub Personal Access Token in Settings → Plugins (stored in OS Keychain)"
                .to_string(),
        )
    };
    result_item(DraftItem {
        id: "github-auth-notice".to_string(),
        title,
        subtitle,
        badge: Some("Keychain".to_string()),
        preview_text: None,
        autocomplete: None,
        score: 1_800,
        primary_action: open_action(
            "open-github-tokens",
            "Open GitHub Tokens",
            "https://github.com/settings/tokens",
        ),
        secondary_actions: Vec::new(),
    })
}

pub(crate) fn quick_items(terms: &str) -> Vec<ResultItem> {
    let mut items = vec![result_item(DraftItem {
        id: "open-github".to_string(),
        title: "Open GitHub".to_string(),
        subtitle: "github.com".to_string(),
        badge: None,
        preview_text: None,
        autocomplete: Some("gh ".to_string()),
        score: 100,
        primary_action: open_action("open-github", "Open", "https://github.com"),
        secondary_actions: Vec::new(),
    })];
    let trimmed = terms.trim();
    if trimmed.is_empty() {
        return items;
    }
    let encoded = encode_query_component(trimmed);
    items.push(result_item(DraftItem {
        id: format!("search:{trimmed}"),
        title: format!("Search GitHub for '{trimmed}'"),
        subtitle: "github.com/search".to_string(),
        badge: None,
        preview_text: None,
        autocomplete: Some(format!("gh {trimmed}")),
        score: 700,
        primary_action: open_action(
            "search-repos",
            "Search",
            &format!("https://github.com/search?q={encoded}&type=repositories"),
        ),
        secondary_actions: Vec::new(),
    }));
    items.push(result_item(DraftItem {
        id: format!("issues:{trimmed}"),
        title: format!("Search GitHub Issues for '{trimmed}'"),
        subtitle: "github.com/search".to_string(),
        badge: None,
        preview_text: None,
        autocomplete: Some(format!("gh issue:{trimmed}")),
        score: 680,
        primary_action: open_action(
            "search-issues",
            "Search issues",
            &format!("https://github.com/search?q={encoded}&type=issues"),
        ),
        secondary_actions: Vec::new(),
    }));
    if let Some(repo) = repo_jump_terms(trimmed) {
        let url = format!("https://github.com/{repo}");
        items.push(result_item(DraftItem {
            id: format!("jump:{repo}"),
            title: repo.clone(),
            subtitle: "Open on GitHub".to_string(),
            badge: None,
            preview_text: None,
            autocomplete: Some(format!("gh {repo}")),
            score: 900,
            primary_action: open_action("open-repo", "Open", &url),
            secondary_actions: vec![
                copy_action("copy-url", "Copy URL", &url),
                copy_action(
                    "copy-clone",
                    "Copy clone command",
                    &format!("git clone {url}.git"),
                ),
            ],
        }));
    }
    items
}

pub(crate) fn repo_jump_terms(terms: &str) -> Option<String> {
    if let Some(repo) = clean_repo(terms) {
        return Some(repo);
    }
    let stripped = strip_prefix_ignore_ascii_case(terms, "issue:")
        .or_else(|| strip_prefix_ignore_ascii_case(terms, "pr:"))?;
    clean_repo(stripped.trim())
}

pub(crate) fn clean_repo(terms: &str) -> Option<String> {
    let (owner, repo) = terms.split_once('/')?;
    if owner.is_empty() || repo.is_empty() || repo.contains('/') {
        return None;
    }
    if owner.chars().any(char::is_whitespace) || repo.chars().any(char::is_whitespace) {
        return None;
    }
    if !owner.chars().all(is_repo_char) || !repo.chars().all(is_repo_char) {
        return None;
    }
    Some(format!("{owner}/{repo}"))
}

pub(crate) fn is_repo_char(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.')
}

pub(crate) struct DraftItem {
    id: String,
    title: String,
    subtitle: String,
    badge: Option<String>,
    preview_text: Option<String>,
    autocomplete: Option<String>,
    score: i64,
    primary_action: ItemAction,
    secondary_actions: Vec<ItemAction>,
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
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub(crate) fn limit_items(mut items: Vec<ResultItem>, limit: u32) -> Vec<ResultItem> {
    if limit > 0 && items.len() > usize::try_from(limit).unwrap_or(usize::MAX) {
        let keep = usize::try_from(limit).unwrap_or(items.len());
        items.truncate(keep);
    }
    items
}

#[derive(Deserialize)]
pub(crate) struct RepoHit {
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
pub(crate) struct IssueHit {
    title: String,
    html_url: String,
    #[serde(default)]
    number: u64,
    #[serde(default)]
    state: Option<String>,
    #[serde(default)]
    pull_request: Option<serde_json::Value>,
}
