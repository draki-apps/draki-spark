use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use tokio::task::JoinSet;

use super::SparkEngine;
use super::discovery::{ensure_bare_trigger_completes, plugin_discovery_items};
use super::providers::{app_query, clipboard_query, file_query, plugin_query, system_query};
use super::route::{QueryRoute, route_for};
use super::tiers::{apply_global_tiers, direct_url_item};
use crate::context_rank::{SummonContext, build_lazy_empty_state_items, rank_items_smart};
use crate::files::{browse_path_with_pin, equivalent_paths};
use crate::model::{QueryResponse, SearchItem, TriggerBadge};

const GLOBAL_FILE_LIMIT: usize = 6;

pub(super) async fn search_with_context(
    engine: &SparkEngine,
    raw_query: &str,
    limit: usize,
    summon_ctx: &SummonContext,
) -> QueryResponse {
    let generation = engine.generation.fetch_add(1, Ordering::AcqRel) + 1;
    let cancel = engine.scope.token().child_token();
    engine.supersede(cancel.clone());
    let trimmed = raw_query.trim();
    if trimmed.is_empty() {
        if limit == 0 || cancel.is_cancelled() {
            return QueryResponse {
                generation,
                trigger_badge: None,
                items: Vec::new(),
                status_hint: if cancel.is_cancelled() {
                    "Cancelled".to_string()
                } else {
                    String::new()
                },
            };
        }
        let triggers = engine.plugins.cached_static_triggers();
        let snippets_enabled = triggers
            .iter()
            .any(|meta| meta.plugin_id == "snippets" || meta.trigger.eq_ignore_ascii_case("snip"));
        let mut items = build_lazy_empty_state_items(
            summon_ctx,
            &triggers,
            engine.is_core_plugin_enabled("clipboard"),
            snippets_enabled,
            engine.is_core_plugin_enabled("files"),
        );
        if !engine.is_core_plugin_enabled("web-search") {
            items.retain(|item| item.id != "empty:gg");
        }
        let ai_enabled = triggers
            .iter()
            .any(|meta| meta.plugin_id == "ai" || meta.trigger.eq_ignore_ascii_case("gpt"));
        if !ai_enabled {
            items.retain(|item| item.id != "empty:gpt");
        }
        items.truncate(limit);
        let status_hint =
            if summon_ctx.focused_in_text_input && engine.is_core_plugin_enabled("clipboard") {
                "Text input focused · Press → or ↵ for Clipboard History".to_string()
            } else {
                format!("{} quick actions", items.len())
            };
        return QueryResponse {
            generation,
            trigger_badge: None,
            items,
            status_hint,
        };
    }

    let (context, mut badge) = engine.parse_query(raw_query, generation, limit);
    let route = route_for(context.trigger.as_deref(), badge.as_ref());
    if limit == 0 || cancel.is_cancelled() {
        return QueryResponse {
            generation,
            trigger_badge: badge,
            items: Vec::new(),
            status_hint: status_hint(route, 0, cancel.is_cancelled()),
        };
    }

    if let Some(items) = permission_guidance(engine, context.trigger.as_deref()) {
        let zh = crate::preferences::is_zh_display_locale();
        let count = items.len();
        return QueryResponse {
            generation,
            trigger_badge: badge,
            items,
            status_hint: if zh {
                format!("{count} 项需要系统权限")
            } else {
                format!("{count} permissions required")
            },
        };
    }

    let mut items = Vec::new();
    let mut tasks = JoinSet::new();
    match route {
        QueryRoute::Clipboard => {
            if engine.is_core_plugin_enabled("clipboard") {
                engine.fanout(
                    &mut tasks,
                    cancel.clone(),
                    clipboard_query(Arc::clone(&engine.clipboard), context.terms.clone(), limit),
                );
            }
        }
        QueryRoute::Browse => {
            if engine.is_core_plugin_enabled("files") {
                let terms = context.terms.clone();
                let pin = summon_ctx.pin_path.as_deref().map(PathBuf::from);
                let fixture = crate::bdd_fixture::active();
                let blocking = tokio::task::spawn_blocking(move || {
                    crate::bdd_fixture::run_with_fixture(fixture, move || {
                        browse_path_with_pin(&terms, limit, pin.as_deref())
                    })
                });
                tokio::select! {
                    biased;
                    _ = cancel.cancelled() => {}
                    joined = blocking => {
                        if let Ok((browse_badge, browsed)) = joined {
                            badge = Some(browse_badge);
                            items.extend(browsed);
                        }
                    }
                }
            }
        }
        QueryRoute::FileSearch => {
            if engine.is_core_plugin_enabled("files") {
                engine.record_file_search();
                engine.fanout(
                    &mut tasks,
                    cancel.clone(),
                    file_query(context.terms.clone(), limit, cancel.clone()),
                );
            }
        }
        QueryRoute::Plugin => {
            if engine.is_core_plugin_enabled("web-search")
                && let Some((_, item)) = engine.web_search.match_trigger(trimmed)
            {
                items.push(item);
            }
            engine.fanout(
                &mut tasks,
                cancel.clone(),
                plugin_query(Arc::clone(&engine.plugins), context.clone(), cancel.clone()),
            );
        }
        QueryRoute::Web => {
            if engine.is_core_plugin_enabled("web-search")
                && let Some((_, item)) = engine.web_search.match_trigger(trimmed)
            {
                items.push(item);
            }
        }
        QueryRoute::Global => {
            let terms = context.terms.clone();
            engine.fanout(
                &mut tasks,
                cancel.clone(),
                app_query(Arc::clone(&engine.apps), terms.clone(), limit),
            );
            engine.fanout(
                &mut tasks,
                cancel.clone(),
                system_query(terms.clone(), limit),
            );
            if engine.is_core_plugin_enabled("files") && terms.chars().count() >= 2 {
                engine.record_file_search();
                engine.fanout(
                    &mut tasks,
                    cancel.clone(),
                    file_query(terms.clone(), limit.min(GLOBAL_FILE_LIMIT), cancel.clone()),
                );
            }
            if let Some(url_item) = direct_url_item(&terms) {
                items.push(url_item);
            }
            engine.fanout(
                &mut tasks,
                cancel.clone(),
                plugin_query(Arc::clone(&engine.plugins), context.clone(), cancel.clone()),
            );
            if engine.is_core_plugin_enabled("calculator")
                && let Some(item) = engine.calculator.evaluate(&terms)
            {
                items.push(item);
            }
        }
    }

    while let Some(joined) = tasks.join_next().await {
        if let Ok(batch) = joined {
            items.extend(batch);
        }
    }

    let cancelled = cancel.is_cancelled();
    if !cancelled {
        match route {
            QueryRoute::Global => {
                let query = context.terms.trim();
                if query.chars().count() >= 2 {
                    let triggers = engine.plugins.cached_static_triggers();
                    items.extend(plugin_discovery_items(&triggers, query));
                }
            }
            QueryRoute::Plugin if context.terms.is_empty() && !context.raw_query.ends_with(' ') => {
                if let Some(trigger) = context.trigger.as_deref() {
                    ensure_bare_trigger_completes(&mut items, trigger);
                }
            }
            _ => {}
        }
    }
    if items.is_empty()
        && !cancelled
        && engine.is_core_plugin_enabled("web-search")
        && matches!(route, QueryRoute::Global | QueryRoute::Plugin)
    {
        items.extend(engine.web_search.fallback_items(trimmed));
    }
    let query_key = context.terms.trim().to_ascii_lowercase();
    let latched_id = if query_key.is_empty() {
        None
    } else {
        engine
            .latches
            .lock()
            .expect("spark-engine latches mutex poisoned")
            .get(&query_key)
            .cloned()
    };
    if !cancelled && matches!(route, QueryRoute::Global) {
        apply_global_tiers(&mut items, &context.terms, latched_id.as_deref());
    }
    let pinned_item = summon_ctx.pin_path.as_deref().and_then(|pin| {
        items
            .iter()
            .find(|item| {
                item.path
                    .as_deref()
                    .is_some_and(|path| equivalent_paths(path, pin))
            })
            .cloned()
    });
    let mut response = {
        let usage = engine
            .usage_counts
            .lock()
            .expect("spark-engine usage_counts mutex poisoned");
        finish(FinishSearch {
            generation,
            trigger_badge: badge,
            items,
            limit,
            cancelled,
            route,
            query_terms: &context.terms,
            latched_id: latched_id.as_deref(),
            usage_counts: &usage,
        })
    };
    if let Some(pinned_item) = pinned_item {
        let kept = response.items.iter().any(|item| {
            item.path.as_deref().is_some_and(|path| {
                pinned_item
                    .path
                    .as_deref()
                    .is_some_and(|pin| equivalent_paths(path, pin))
            })
        });
        if !kept {
            response.items.push(pinned_item);
        }
    }
    response
}

fn permission_guidance(engine: &SparkEngine, trigger: Option<&str>) -> Option<Vec<SearchItem>> {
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

struct FinishSearch<'a> {
    generation: u64,
    trigger_badge: Option<TriggerBadge>,
    items: Vec<SearchItem>,
    limit: usize,
    cancelled: bool,
    route: QueryRoute,
    query_terms: &'a str,
    latched_id: Option<&'a str>,
    usage_counts: &'a HashMap<String, u32>,
}

fn finish(params: FinishSearch<'_>) -> QueryResponse {
    let items = rank_and_dedupe(
        params.items,
        params.limit,
        params.query_terms,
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

fn status_hint(route: QueryRoute, count: usize, cancelled: bool) -> String {
    if cancelled {
        return "Cancelled".to_string();
    }
    match route {
        QueryRoute::Clipboard => format!("{count} clipboard items"),
        QueryRoute::Browse => format!("{count} items"),
        QueryRoute::FileSearch => format!("{count} files"),
        QueryRoute::Plugin | QueryRoute::Global => format!("{count} results"),
        QueryRoute::Web => "Web search".to_string(),
    }
}

fn rank_and_dedupe(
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
    rank_items_smart(&mut unique, query_terms, latched_id, usage_counts);
    unique.truncate(limit);
    unique
}
