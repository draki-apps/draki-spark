//! Data-only GitHub search plugin. It returns plain result records; the native host draws them.

#![allow(clippy::too_many_arguments)]

use serde::Deserialize;

use draki::spark_plugin::host::{self, HttpRequest};
use draki::spark_plugin::types::{ActionKind, HttpHeader, ItemAction};

wit_bindgen::generate!({
    path: "../../crates/spark-plugin-host/wit",
    world: "spark-plugin",
});

const USER_AGENT: &str = "draki-spark-github-plugin/0.1";
const MAX_RESULTS: usize = 6;

struct GithubPlugin;

impl Guest for GithubPlugin {
    fn info() -> PluginInfo {
        PluginInfo {
            id: "github".to_string(),
            name: "GitHub".to_string(),
            version: env!("CARGO_PKG_VERSION").to_string(),
            description: "Search GitHub repositories, issues, and pull requests".to_string(),
            default_trigger: "gh".to_string(),
            icon_key: "github".to_string(),
            accent_hex: "#24292F".to_string(),
            placeholder: "Search GitHub repos or type issue:<query>...".to_string(),
        }
    }

    fn query(input: QueryInput) -> Result<Vec<ResultItem>, String> {
        if host::is_canceled() {
            return Ok(Vec::new());
        }
        let quick = quick_items(&input.terms);
        if input.terms.len() < 2 {
            return Ok(limit_items(quick, input.limit));
        }
        match fetch_remote(&input.terms) {
            Remote::Cancelled => Ok(Vec::new()),
            Remote::Unavailable => Ok(limit_items(quick, input.limit)),
            Remote::Items(mut remote) => {
                if host::is_canceled() {
                    return Ok(Vec::new());
                }
                remote.extend(quick);
                Ok(limit_items(remote, input.limit))
            }
        }
    }

    fn execute(action_id: String, payload: String) -> Result<ActionOutcome, String> {
        if host::is_canceled() {
            return Err("canceled".to_string());
        }
        if action_id.starts_with("copy") {
            return Ok(ActionOutcome {
                close_launcher: false,
                toast: Some("Copied".to_string()),
                copy_text: Some(payload),
                open_url: None,
                replace_query: None,
            });
        }
        if action_id.starts_with("open")
            || payload.starts_with("https://")
            || payload.starts_with("http://")
        {
            return Ok(ActionOutcome {
                close_launcher: true,
                toast: None,
                copy_text: None,
                open_url: Some(payload),
                replace_query: None,
            });
        }
        Ok(ActionOutcome {
            close_launcher: false,
            toast: Some(format!("Unknown GitHub action `{action_id}`")),
            copy_text: None,
            open_url: None,
            replace_query: None,
        })
    }
}

export!(GithubPlugin);

enum Remote {
    Cancelled,
    Unavailable,
    Items(Vec<ResultItem>),
}

enum SearchPlan {
    Repos { query: String },
    Issues { query: String },
}

fn fetch_remote(terms: &str) -> Remote {
    if host::is_canceled() {
        return Remote::Cancelled;
    }
    let Some(request) = build_request(terms) else {
        return Remote::Unavailable;
    };
    let response = match host::http_fetch(&request) {
        Ok(response) => response,
        Err(err) => {
            host::log("warn", &format!("github search failed: {err}"));
            return Remote::Unavailable;
        }
    };
    if host::is_canceled() {
        return Remote::Cancelled;
    }
    if !(200..300).contains(&response.status) {
        host::log(
            "warn",
            &format!("github search returned HTTP {}", response.status),
        );
        return Remote::Unavailable;
    }
    match parse_results(terms, &response.body) {
        Some(items) => Remote::Items(items),
        None => {
            host::log("warn", "github search response was not usable JSON");
            Remote::Unavailable
        }
    }
}

fn build_request(terms: &str) -> Option<HttpRequest> {
    let plan = search_plan(terms);
    let query = match &plan {
        SearchPlan::Repos { query } | SearchPlan::Issues { query } => query,
    };
    if query.is_empty() {
        return None;
    }
    let path = match plan {
        SearchPlan::Repos { .. } => "search/repositories",
        SearchPlan::Issues { .. } => "search/issues",
    };
    let url = format!(
        "https://api.github.com/{path}?q={}&per_page={MAX_RESULTS}",
        encode_query_component(query)
    );
    let mut headers = vec![
        HttpHeader {
            name: "User-Agent".to_string(),
            value: USER_AGENT.to_string(),
        },
        HttpHeader {
            name: "Accept".to_string(),
            value: "application/vnd.github+json".to_string(),
        },
    ];
    if let Some(header) = authorization_header() {
        headers.push(header);
    }
    Some(HttpRequest {
        method: "GET".to_string(),
        url,
        headers,
        body: None,
        timeout_ms: Some(3_500),
    })
}

fn authorization_header() -> Option<HttpHeader> {
    let token = host::kv_get("github_token").or_else(|| host::kv_get("token"))?;
    let token = token.trim();
    if token.is_empty() {
        return None;
    }
    Some(HttpHeader {
        name: "Authorization".to_string(),
        value: format!("Bearer {token}"),
    })
}

fn search_plan(terms: &str) -> SearchPlan {
    let trimmed = terms.trim();
    if let Some(rest) = strip_prefix_ignore_ascii_case(trimmed, "issue:") {
        return SearchPlan::Issues {
            query: rest.trim().to_string(),
        };
    }
    if let Some(rest) = strip_prefix_ignore_ascii_case(trimmed, "pr:") {
        let rest = rest.trim();
        let query = if rest.is_empty() {
            "is:pr".to_string()
        } else {
            format!("is:pr {rest}")
        };
        return SearchPlan::Issues { query };
    }
    SearchPlan::Repos {
        query: trimmed.to_string(),
    }
}

fn parse_results(terms: &str, body: &[u8]) -> Option<Vec<ResultItem>> {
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

fn repo_item(item: &serde_json::Value, index: usize) -> Option<ResultItem> {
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

fn issue_item(item: &serde_json::Value, index: usize) -> Option<ResultItem> {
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

fn quick_items(terms: &str) -> Vec<ResultItem> {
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

fn repo_jump_terms(terms: &str) -> Option<String> {
    if let Some(repo) = clean_repo(terms) {
        return Some(repo);
    }
    let stripped = strip_prefix_ignore_ascii_case(terms, "issue:")
        .or_else(|| strip_prefix_ignore_ascii_case(terms, "pr:"))?;
    clean_repo(stripped.trim())
}

fn clean_repo(terms: &str) -> Option<String> {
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

fn is_repo_char(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.')
}

struct DraftItem {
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

fn result_item(draft: DraftItem) -> ResultItem {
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
    }
}

fn open_action(id: &str, label: &str, target: &str) -> ItemAction {
    ItemAction {
        id: id.to_string(),
        label: label.to_string(),
        shortcut_hint: String::new(),
        kind: ActionKind::OpenUrl,
        target: target.to_string(),
    }
}

fn copy_action(id: &str, label: &str, target: &str) -> ItemAction {
    ItemAction {
        id: id.to_string(),
        label: label.to_string(),
        shortcut_hint: String::new(),
        kind: ActionKind::CopyText,
        target: target.to_string(),
    }
}

fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn limit_items(mut items: Vec<ResultItem>, limit: u32) -> Vec<ResultItem> {
    if limit > 0 && items.len() > usize::try_from(limit).unwrap_or(usize::MAX) {
        let keep = usize::try_from(limit).unwrap_or(items.len());
        items.truncate(keep);
    }
    items
}

fn strip_prefix_ignore_ascii_case<'a>(value: &'a str, prefix: &str) -> Option<&'a str> {
    let mut value_chars = value.chars();
    for expected in prefix.chars() {
        let found = value_chars.next()?;
        if !found.eq_ignore_ascii_case(&expected) {
            return None;
        }
    }
    Some(&value[prefix.len()..])
}

fn encode_query_component(input: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut encoded = String::with_capacity(input.len());
    for byte in input.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                encoded.push(byte as char);
            }
            _ => {
                encoded.push('%');
                encoded.push(HEX[(byte >> 4) as usize] as char);
                encoded.push(HEX[(byte & 0x0f) as usize] as char);
            }
        }
    }
    encoded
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
