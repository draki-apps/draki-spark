use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use super::SparkEngine;
use super::discovery::plugin_discovery_items;
use super::providers::{read_apps, status_hint};
use super::route::{QueryRoute, route_for};
use super::search::{
    FinalizeRankedSearch, GLOBAL_FILE_LIMIT, empty_query_response, finalize_ranked_response,
};
use super::tiers::direct_url_item;
use crate::context_rank::SummonContext;
use crate::model::{QueryResponse, SearchItem};
use crate::system::search_system_commands;

const WARM_FILE_CACHE_TTL: Duration = Duration::from_secs(25);
const WARM_FILE_CACHE_CAPACITY: usize = 64;

#[derive(Default)]
pub(super) struct WarmFileCache {
    entries: VecDeque<WarmFileEntry>,
}

struct WarmFileEntry {
    root: PathBuf,
    query: String,
    limit: usize,
    items: Arc<[SearchItem]>,
    stored_at: Instant,
}

impl WarmFileEntry {
    fn fresh(&self, now: Instant) -> bool {
        now.saturating_duration_since(self.stored_at) < WARM_FILE_CACHE_TTL
    }
}

impl WarmFileCache {
    fn get(
        &mut self,
        root: &Path,
        query: &str,
        limit: usize,
        now: Instant,
    ) -> Option<Vec<SearchItem>> {
        self.entries.retain(|entry| entry.fresh(now));
        let hit = self
            .entries
            .iter()
            .rev()
            .find(|entry| entry.root == root && entry.query == query && entry.limit >= limit)?;
        Some(hit.items.iter().take(limit).cloned().collect())
    }

    fn insert(
        &mut self,
        root: PathBuf,
        query: String,
        limit: usize,
        items: Arc<[SearchItem]>,
        now: Instant,
    ) {
        self.entries.retain(|entry| {
            entry.fresh(now) && (entry.root != root || entry.query != query || entry.limit > limit)
        });
        while self.entries.len() >= WARM_FILE_CACHE_CAPACITY {
            self.entries.pop_front();
        }
        self.entries.push_back(WarmFileEntry {
            root,
            query,
            limit,
            items,
            stored_at: now,
        });
    }
}

fn effective_file_root() -> Option<PathBuf> {
    crate::bdd_fixture::active()
        .and_then(|fixture| fixture.home_dir())
        .or_else(dirs::home_dir)
}

pub(super) fn store_warm_files(
    cache: &Mutex<WarmFileCache>,
    terms: &str,
    limit: usize,
    items: &[SearchItem],
) {
    let query = terms.trim().to_lowercase();
    if query.is_empty() || limit == 0 {
        return;
    }
    let Some(root) = effective_file_root() else {
        return;
    };
    let shared: Arc<[SearchItem]> = Arc::from(items);
    let mut guard = cache.lock().unwrap_or_else(|err| err.into_inner());
    guard.insert(root, query, limit, shared, Instant::now());
}

pub(super) fn cached_warm_files(
    cache: &Mutex<WarmFileCache>,
    terms: &str,
    limit: usize,
) -> Option<Vec<SearchItem>> {
    let query = terms.trim().to_lowercase();
    if query.is_empty() || limit == 0 {
        return None;
    }
    let root = effective_file_root()?;
    let mut guard = cache.lock().unwrap_or_else(|err| err.into_inner());
    guard.get(&root, &query, limit, Instant::now())
}

pub(super) fn needs_async_tier2(engine: &SparkEngine, raw_query: &str, limit: usize) -> bool {
    let trimmed = raw_query.trim();
    if trimmed.is_empty() || limit == 0 {
        return false;
    }
    let (context, badge) = engine.parse_query(raw_query, 0, limit);
    let route = route_for(context.trigger.as_deref(), badge.as_ref());
    match route {
        QueryRoute::Web => false,
        QueryRoute::Clipboard => engine.is_core_plugin_enabled("clipboard"),
        QueryRoute::Browse => engine.is_core_plugin_enabled("files"),
        QueryRoute::FileSearch => {
            engine.is_core_plugin_enabled("files")
                && cached_warm_files(&engine.warm_files, &context.terms, limit).is_none()
        }
        QueryRoute::Plugin => true,
        QueryRoute::Global => {
            let explicit_calc_hit = trimmed.starts_with('=')
                && engine.is_core_plugin_enabled("calculator")
                && engine.calculator.evaluate(&context.terms).is_some();
            if explicit_calc_hit {
                return false;
            }
            let file_limit = limit.min(GLOBAL_FILE_LIMIT);
            let needs_files = engine.is_core_plugin_enabled("files")
                && context.terms.chars().count() >= 2
                && cached_warm_files(&engine.warm_files, &context.terms, file_limit).is_none();
            let needs_plugins = !engine.plugins.cached_static_triggers().is_empty();
            needs_files || needs_plugins
        }
    }
}

pub(super) fn search_instant_local(
    engine: &SparkEngine,
    raw_query: &str,
    limit: usize,
    summon_ctx: &SummonContext,
) -> Option<QueryResponse> {
    let trimmed = raw_query.trim();
    if trimmed.is_empty() {
        engine.cancel_active_search();
        let generation = engine.generation.fetch_add(1, Ordering::AcqRel) + 1;
        return Some(empty_query_response(
            engine, generation, limit, summon_ctx, false,
        ));
    }

    let (mut context, badge) = engine.parse_query(raw_query, 0, limit);
    let route = route_for(context.trigger.as_deref(), badge.as_ref());
    if limit == 0 {
        engine.cancel_active_search();
        let generation = engine.generation.fetch_add(1, Ordering::AcqRel) + 1;
        return Some(QueryResponse {
            generation,
            trigger_badge: badge,
            items: Vec::new(),
            status_hint: status_hint(route, 0, false),
        });
    }

    let items = match route {
        QueryRoute::Clipboard | QueryRoute::Browse => return None,
        QueryRoute::FileSearch => {
            if !engine.is_core_plugin_enabled("files") {
                return None;
            }
            cached_warm_files(&engine.warm_files, &context.terms, limit)?
        }
        QueryRoute::Web => {
            let mut web_items = Vec::new();
            if engine.is_core_plugin_enabled("web-search")
                && let Some((_, item)) = engine.web_search.match_trigger(trimmed)
            {
                web_items.push(item);
            }
            web_items
        }
        QueryRoute::Plugin => {
            let trigger = context.trigger.as_deref()?;
            if engine.plugins.required_os_permissions(trigger).is_some() {
                return None;
            }
            if engine.is_core_plugin_enabled("web-search")
                && let Some((_, item)) = engine.web_search.match_trigger(trimmed)
            {
                vec![item]
            } else {
                return None;
            }
        }
        QueryRoute::Global => {
            let terms = context.terms.as_str();
            let calc_item = engine
                .is_core_plugin_enabled("calculator")
                .then(|| engine.calculator.evaluate(terms))
                .flatten();
            if (trimmed.starts_with('=') || terms.trim_start().starts_with('='))
                && let Some(calc_item) = calc_item
            {
                vec![calc_item]
            } else {
                let mut global_items = read_apps(&engine.apps).search(terms, limit);
                global_items.extend(search_system_commands(terms, limit));
                if engine.is_core_plugin_enabled("files")
                    && terms.chars().count() >= 2
                    && let Some(warm) =
                        cached_warm_files(&engine.warm_files, terms, limit.min(GLOBAL_FILE_LIMIT))
                {
                    global_items.extend(warm);
                }
                if let Some(url_item) = direct_url_item(terms) {
                    global_items.push(url_item);
                }
                if let Some(calc_item) = calc_item {
                    global_items.push(calc_item);
                }
                let query = terms.trim();
                if query.chars().count() >= 2 {
                    let triggers = engine.plugins.cached_static_triggers();
                    global_items.extend(plugin_discovery_items(&triggers, query));
                }
                global_items
            }
        }
    };

    engine.cancel_active_search();
    let generation = engine.generation.fetch_add(1, Ordering::AcqRel) + 1;
    context.generation = generation;
    Some(finalize_ranked_response(FinalizeRankedSearch {
        engine,
        context: &context,
        trimmed,
        badge,
        route,
        items,
        limit,
        cancelled: false,
        summon_ctx,
    }))
}

pub(super) fn permission_guidance(
    engine: &SparkEngine,
    trigger: Option<&str>,
) -> Option<Vec<SearchItem>> {
    let trigger = trigger?;
    let (plugin_id, plugin_name, required) = engine.plugins.required_os_permissions(trigger)?;
    let missing = missing_permissions(engine, &required);
    if missing.is_empty() {
        return None;
    }
    let zh = crate::preferences::is_zh_display_locale();
    Some(
        missing
            .iter()
            .map(|perm| {
                crate::permissions::permission_guidance_item(&plugin_id, &plugin_name, perm, zh)
            })
            .collect(),
    )
}

fn missing_permissions(
    engine: &SparkEngine,
    required: &[String],
) -> Vec<crate::permissions::OsPermissionStatus> {
    #[cfg(test)]
    if let Some(statuses) = engine
        .test_os_statuses
        .lock()
        .expect("spark-engine permission probe poisoned")
        .clone()
    {
        return crate::permissions::missing_from_statuses(required, &statuses);
    }
    let _ = engine;
    crate::permissions::missing_required_os_permissions(required)
}
