use spark_plugin_guest::{HttpHeader, action_exec};

use crate::ResultItem;
use crate::cache::redact_secrets;
use crate::items::{
    DraftItem, MAX_DESC_CHARS, copy_action, one_line, open_action, result_item, truncate_utf8_chars,
};
use crate::plan::{encode_query_component, strip_prefix_ignore_ascii_case};

const PAT_SETTINGS_URL: &str = "https://github.com/settings/tokens";

pub(crate) fn http_error_hint(
    status: u16,
    headers: &[HttpHeader],
    body: &[u8],
    active_token: Option<&str>,
    terms: &str,
) -> ResultItem {
    let has_token = active_token.is_some();
    let api_msg = extract_api_message(body, active_token);
    let rate_limited = status == 429
        || header_eq(headers, "x-ratelimit-remaining", "0")
        || header_present(headers, "retry-after")
        || api_msg
            .as_deref()
            .is_some_and(|msg| msg.to_ascii_lowercase().contains("rate limit"));

    let encoded = encode_query_component(terms.trim());
    let web_search_url = format!("https://github.com/search?q={encoded}&type=repositories");

    if status == 401 {
        return result_item(DraftItem {
            id: "github:hint:auth-401".to_string(),
            title: "GitHub token rejected (HTTP 401)".to_string(),
            subtitle:
                "Update or clear your GitHub token in Settings → Plugins (stored in OS Keychain)"
                    .to_string(),
            badge: Some("Keychain".to_string()),
            preview_text: api_msg,
            autocomplete: None,
            score: 1_850,
            primary_action: open_action("open-pat", "Manage GitHub PAT", PAT_SETTINGS_URL),
            secondary_actions: vec![
                open_action("search-web", "Search on github.com", &web_search_url),
                action_exec("refresh", "Clear cache & retry", terms),
            ],
        });
    }

    if rate_limited {
        let subtitle = if has_token {
            "Authenticated rate limit reached — wait ~60s or press Enter to search on github.com"
        } else {
            "Unauthenticated limit hit (10 req/min) — save a GitHub token in Settings → Plugins (OS Keychain)"
        };
        let primary = if has_token {
            open_action("search-web", "Search on github.com", &web_search_url)
        } else {
            open_action("open-pat", "Set up GitHub PAT", PAT_SETTINGS_URL)
        };
        return result_item(DraftItem {
            id: format!("github:hint:rate-limit-{status}"),
            title: format!("GitHub API rate limit reached (HTTP {status})"),
            subtitle: subtitle.to_string(),
            badge: Some("Rate Limit".to_string()),
            preview_text: api_msg,
            autocomplete: None,
            score: 1_850,
            primary_action: primary,
            secondary_actions: vec![
                open_action("search-web", "Search on github.com", &web_search_url),
                action_exec("refresh", "Retry now", terms),
            ],
        });
    }

    result_item(DraftItem {
        id: "github:hint:forbidden-403".to_string(),
        title: "GitHub access forbidden (HTTP 403)".to_string(),
        subtitle:
            "Verify your GitHub token permissions in Settings → Plugins (OS Keychain) or SAML SSO"
                .to_string(),
        badge: Some("403".to_string()),
        preview_text: api_msg,
        autocomplete: None,
        score: 1_850,
        primary_action: open_action("open-pat", "Check GitHub PAT", PAT_SETTINGS_URL),
        secondary_actions: vec![open_action(
            "search-web",
            "Search on github.com",
            &web_search_url,
        )],
    })
}

fn extract_api_message(body: &[u8], active_token: Option<&str>) -> Option<String> {
    let value: serde_json::Value = serde_json::from_slice(body).ok()?;
    let msg = value.get("message")?.as_str()?;
    let clean = one_line(&redact_secrets(msg, active_token));
    if clean.is_empty() {
        None
    } else {
        Some(truncate_utf8_chars(&clean, MAX_DESC_CHARS))
    }
}

fn header_eq(headers: &[HttpHeader], name: &str, expected: &str) -> bool {
    headers
        .iter()
        .any(|h| h.name.eq_ignore_ascii_case(name) && h.value.trim() == expected)
}

fn header_present(headers: &[HttpHeader], name: &str) -> bool {
    headers
        .iter()
        .any(|h| h.name.eq_ignore_ascii_case(name) && !h.value.trim().is_empty())
}

pub(crate) fn refresh_item(terms: &str) -> ResultItem {
    result_item(DraftItem {
        id: "github:refresh".to_string(),
        title: "Refresh GitHub Results".to_string(),
        subtitle: "Bypass 60s cache and fetch fresh results from api.github.com".to_string(),
        badge: Some("Cache".to_string()),
        preview_text: None,
        autocomplete: None,
        score: 650,
        primary_action: action_exec("refresh", "Refresh", terms),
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
    let display_terms = truncate_utf8_chars(&one_line(trimmed), 64);
    let encoded = encode_query_component(trimmed);
    items.push(result_item(DraftItem {
        id: format!("search:{display_terms}"),
        title: format!("Search GitHub for '{display_terms}'"),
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
        id: format!("issues:{display_terms}"),
        title: format!("Search GitHub Issues for '{display_terms}'"),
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
