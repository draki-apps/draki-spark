//! Fuzzy bookmark search over Chromium JSON and Firefox places.

#![cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]

mod load;

#[cfg(test)]
mod tests;

use spark_plugin_guest::{
    ActionKind, ActionOutcome, HostApi, PluginInfo, QueryInput, ResultItem, SparkGuestPlugin,
    WasmHost, fuzzy_score, item_action,
};

struct BookmarksPlugin;

impl SparkGuestPlugin for BookmarksPlugin {
    fn info() -> PluginInfo {
        PluginInfo {
            id: "bookmarks".into(),
            name: "Bookmarks".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            description:
                "Search Chrome, Chromium, Arc, Brave, Edge, Vivaldi, and Firefox bookmarks".into(),
            default_trigger: "bm".into(),
            icon_key: "bookmark".into(),
            accent_hex: "#FF9F0A".into(),
            placeholder: "Search bookmarks".into(),
        }
    }

    fn query(input: QueryInput) -> Result<Vec<ResultItem>, String> {
        query_with(&WasmHost, input)
    }

    fn execute(action_id: String, _payload: String) -> Result<ActionOutcome, String> {
        Err(format!("unsupported bookmarks action `{action_id}`"))
    }
}

pub(crate) fn query_with(
    host: &(impl HostApi + ?Sized),
    input: QueryInput,
) -> Result<Vec<ResultItem>, String> {
    if host.is_canceled() {
        return Ok(Vec::new());
    }
    let bookmarks = load::collect(host)?;
    if host.is_canceled() {
        return Ok(Vec::new());
    }
    Ok(rank(&bookmarks, &input.terms, input.limit))
}

pub(crate) struct Bookmark {
    pub browser: String,
    pub profile: String,
    pub title: String,
    pub url: String,
    pub folder: String,
}

fn rank(bookmarks: &[Bookmark], query: &str, limit: u32) -> Vec<ResultItem> {
    let mut items = Vec::new();
    for (index, bookmark) in bookmarks.iter().enumerate() {
        let Some(score) = fuzzy_score(query, &[&bookmark.title, &bookmark.url, &bookmark.folder])
        else {
            continue;
        };
        let subtitle = if bookmark.folder.is_empty() {
            bookmark.url.clone()
        } else {
            format!("{} · {}", bookmark.folder, bookmark.url)
        };
        items.push(ResultItem {
            id: format!(
                "bookmarks:{}:{}:{index}",
                bookmark.browser, bookmark.profile
            ),
            title: bookmark.title.clone(),
            subtitle,
            icon_key: "bookmark".into(),
            badge: Some(bookmark.browser.clone()),
            path: None,
            preview_text: None,
            autocomplete: None,
            score,
            primary_action: item_action(
                "open",
                "Open",
                "↩",
                ActionKind::OpenUrl,
                bookmark.url.clone(),
            ),
            secondary_actions: vec![item_action(
                "copy-url",
                "Copy URL",
                "⌘C",
                ActionKind::CopyText,
                bookmark.url.clone(),
            )],
            control: None,
        });
    }
    items.sort_by(|left, right| {
        right
            .score
            .cmp(&left.score)
            .then_with(|| left.title.cmp(&right.title))
            .then_with(|| left.id.cmp(&right.id))
    });
    if limit > 0 {
        items.truncate(usize::try_from(limit).unwrap_or(items.len()));
    }
    items
}

spark_plugin_guest::export_spark_plugin!(BookmarksPlugin);
