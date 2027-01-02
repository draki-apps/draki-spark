use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::{Arc, RwLock};

use tokio_util::sync::CancellationToken;

use super::route::QueryRoute;
use super::{MAX_LOCAL_QUERY_BYTES, clamp_query_utf8};
use crate::apps::AppIndex;
use crate::clipboard::ClipboardStore;
use crate::context_rank::rank_items_smart;
use crate::files::search_files;
use crate::model::{
    AsyncPluginProvider, ItemAction, ItemKind, PluginTriggerMeta, QueryContext, QueryResponse,
    SearchItem, TriggerBadge,
};
use crate::stores::{QuicklinkStore, SnippetStore};
use crate::system::search_system_commands;

const INLINE_DEDUP_CAP: usize = 32;

pub(super) fn read_apps(apps: &Arc<RwLock<AppIndex>>) -> std::sync::RwLockReadGuard<'_, AppIndex> {
    apps.read()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

pub(super) fn write_apps(
    apps: &Arc<RwLock<AppIndex>>,
) -> std::sync::RwLockWriteGuard<'_, AppIndex> {
    apps.write()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

pub(super) async fn clipboard_query(
    clipboard: Arc<ClipboardStore>,
    terms: String,
    limit: usize,
) -> Vec<SearchItem> {
    let bounded = clamp_query_utf8(terms.trim(), MAX_LOCAL_QUERY_BYTES);
    clipboard.search(bounded, limit).unwrap_or_default()
}

pub(super) async fn file_query(
    terms: String,
    limit: usize,
    cancel: CancellationToken,
) -> Vec<SearchItem> {
    let bounded = clamp_query_utf8(terms.trim(), MAX_LOCAL_QUERY_BYTES);
    search_files(bounded, limit, cancel).await
}

pub(super) async fn plugin_query(
    plugins: Arc<dyn AsyncPluginProvider>,
    context: QueryContext,
    cancel: CancellationToken,
) -> Vec<SearchItem> {
    plugins.query(context, cancel).await
}

pub(super) async fn app_query(
    apps: Arc<RwLock<AppIndex>>,
    terms: String,
    limit: usize,
) -> Vec<SearchItem> {
    let bounded = clamp_query_utf8(terms.trim(), MAX_LOCAL_QUERY_BYTES);
    read_apps(&apps).search(bounded, limit)
}

pub(super) async fn system_query(terms: String, limit: usize) -> Vec<SearchItem> {
    let bounded = clamp_query_utf8(terms.trim(), MAX_LOCAL_QUERY_BYTES);
    search_system_commands(bounded, limit)
}

pub(super) fn inject_latched_catalog_item(
    apps: &Arc<RwLock<AppIndex>>,
    latched_id: Option<&str>,
    items: &mut Vec<SearchItem>,
) {
    let Some(latched_id) = latched_id else {
        return;
    };
    if items.iter().any(|item| item.id == latched_id) {
        return;
    }
    if let Some(app) = read_apps(apps).item_by_id(latched_id, 0) {
        items.push(app);
    }
}

pub(super) fn resolve_frecency_catalog_items(
    apps: &Arc<RwLock<AppIndex>>,
    top_ids: &[String],
    triggers: &[PluginTriggerMeta],
    limit: usize,
) -> Vec<SearchItem> {
    if top_ids.is_empty() || limit == 0 {
        return Vec::new();
    }
    let apps = read_apps(apps);
    let mut out = Vec::with_capacity(limit.min(top_ids.len()));
    for id in top_ids {
        if out.len() >= limit {
            break;
        }
        if let Some(item) = apps.item_by_id(id, 0) {
            out.push(item);
        } else if let Some(cmd_id) = id.strip_prefix("system:")
            && let Some(item) = search_system_commands(cmd_id, 4)
                .into_iter()
                .find(|item| item.id == *id)
        {
            out.push(item);
        } else if let Some(plugin_id) = id.strip_prefix("plugin-entry:")
            && let Some(meta) = triggers.iter().find(|m| m.plugin_id == plugin_id)
        {
            let query = format!("{} ", meta.trigger.trim());
            out.push(SearchItem {
                id: id.clone(),
                title: meta.name.clone(),
                subtitle: meta.trigger.trim().to_string(),
                kind: ItemKind::Plugin,
                icon_key: meta.icon_key.clone(),
                path: None,
                preview_text: None,
                badge: Some("→".to_string()),
                autocomplete: Some(query.clone()),
                score: 0,
                primary_action: ItemAction::CompleteQuery { query },
                secondary_actions: Vec::new(),
                control: None,
            });
        }
    }
    out
}

pub(super) fn exact_quicklink_and_snippet_ids(
    config_dir: &Path,
    items: &[SearchItem],
    query_terms: &str,
) -> HashSet<String> {
    let trimmed = clamp_query_utf8(query_terms.trim(), MAX_LOCAL_QUERY_BYTES).trim();
    if trimmed.is_empty() {
        return HashSet::new();
    }
    let mut has_ql = false;
    let mut has_snip = false;
    for item in items {
        has_ql |= item.id.starts_with("ql:");
        has_snip |= item.id.starts_with("snippets:");
        if has_ql && has_snip {
            break;
        }
    }
    if !has_ql && !has_snip {
        return HashSet::new();
    }
    let mut exact = HashSet::new();
    let first_token = trimmed.split_whitespace().next().unwrap_or(trimmed);
    if has_ql && config_dir.join("quicklinks.json").is_file() {
        for entry in QuicklinkStore::new(config_dir).list() {
            if !entry.keyword.is_empty()
                && (entry.keyword.eq_ignore_ascii_case(trimmed)
                    || entry.keyword.eq_ignore_ascii_case(first_token))
            {
                exact.insert(format!("ql:{}", entry.id));
            }
        }
    }
    if has_snip && config_dir.join("snippets.json").is_file() {
        for entry in SnippetStore::new(config_dir).list() {
            if entry
                .keywords
                .iter()
                .any(|kw| kw.eq_ignore_ascii_case(trimmed))
            {
                exact.insert(format!("snippets:{}", entry.id));
            }
        }
    }
    exact
}

pub(super) struct FinishSearch<'a> {
    pub(super) generation: u64,
    pub(super) trigger_badge: Option<TriggerBadge>,
    pub(super) items: Vec<SearchItem>,
    pub(super) limit: usize,
    pub(super) cancelled: bool,
    pub(super) route: QueryRoute,
    pub(super) query_terms: &'a str,
    pub(super) latched_id: Option<&'a str>,
    pub(super) usage_counts: &'a HashMap<String, u32>,
}

pub(super) fn finish_search(params: FinishSearch<'_>) -> QueryResponse {
    let bounded_terms = clamp_query_utf8(params.query_terms.trim(), MAX_LOCAL_QUERY_BYTES);
    let items = rank_and_dedupe(
        params.items,
        params.limit,
        bounded_terms,
        params.latched_id,
        params.usage_counts,
    );
    let count = items.len();
    QueryResponse {
        generation: params.generation,
        trigger_badge: params.trigger_badge,
        items,
        status_hint: status_hint(params.route, count, params.cancelled),
    }
}

pub(super) fn status_hint(route: QueryRoute, count: usize, cancelled: bool) -> String {
    if cancelled {
        return crate::i18n::t("shell.cancelled");
    }
    let count_arg = [("count", crate::i18n::FormatValue::from(count as i64))];
    match route {
        QueryRoute::Clipboard => crate::i18n::format("shell.clipboardCount", &count_arg),
        QueryRoute::Browse => crate::i18n::format("shell.itemsCount", &count_arg),
        QueryRoute::FileSearch => crate::i18n::format("shell.filesCount", &count_arg),
        QueryRoute::Plugin | QueryRoute::Global => {
            crate::i18n::format("shell.resultsCount", &count_arg)
        }
        QueryRoute::Web => crate::i18n::t("shell.webSearchHint"),
    }
}

pub(super) fn rank_and_dedupe(
    items: Vec<SearchItem>,
    limit: usize,
    query_terms: &str,
    latched_id: Option<&str>,
    usage_counts: &HashMap<String, u32>,
) -> Vec<SearchItem> {
    if limit == 0 || items.is_empty() {
        return Vec::new();
    }
    let mut unique: Vec<SearchItem> = Vec::with_capacity(items.len());
    if items.len() <= INLINE_DEDUP_CAP {
        for item in items {
            if let Some(existing) = unique.iter_mut().find(|u| u.id == item.id) {
                if item.score > existing.score {
                    *existing = item;
                }
            } else {
                unique.push(item);
            }
        }
    } else {
        let mut index_by_id: HashMap<String, usize> = HashMap::with_capacity(items.len());
        for item in items {
            if let Some(&idx) = index_by_id.get(&item.id) {
                if item.score > unique[idx].score {
                    unique[idx] = item;
                }
            } else {
                let idx = unique.len();
                index_by_id.insert(item.id.clone(), idx);
                unique.push(item);
            }
        }
    }
    rank_items_smart(&mut unique, query_terms, latched_id, usage_counts);
    unique.truncate(limit);
    unique
}
