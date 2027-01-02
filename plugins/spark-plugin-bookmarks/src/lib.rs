//! Fuzzy & boundary-aware bookmark search over Chromium JSON and Firefox places.

#![cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]

mod load;
mod rank;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_rank;

use spark_plugin_guest::{
    ActionOutcome, HostApi, PluginInfo, QueryInput, ResultItem, SparkGuestPlugin, WasmHost,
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
    let triggered = input
        .trigger
        .as_deref()
        .map(str::trim)
        .is_some_and(|t| !t.is_empty());
    let query_text = if triggered || !input.terms.trim().is_empty() {
        input.terms.trim()
    } else {
        input.raw_query.trim()
    };
    if !triggered && query_text.chars().count() < 2 {
        return Ok(Vec::new());
    }
    if triggered
        && !input
            .trigger
            .as_deref()
            .unwrap_or("")
            .trim()
            .eq_ignore_ascii_case("bm")
    {
        return Ok(Vec::new());
    }
    let bookmarks = load::collect(host)?;
    if host.is_canceled() {
        return Ok(Vec::new());
    }
    Ok(rank::rank_bookmarks(&bookmarks, query_text, input.limit))
}

#[derive(Debug, Clone)]
pub(crate) struct Bookmark {
    pub browser: String,
    pub profile: String,
    pub title: String,
    pub url: String,
    pub folder: String,
    pub last_used_us: i64,
    pub duplicate_count: u32,
}

spark_plugin_guest::export_spark_plugin!(BookmarksPlugin);
