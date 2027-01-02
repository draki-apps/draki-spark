use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use tokio::task::JoinSet;

use super::discovery::{ensure_bare_trigger_completes, plugin_discovery_items};
use super::instant::{permission_guidance, store_warm_files};
use super::providers::{
    FinishSearch, app_query, clipboard_query, exact_quicklink_and_snippet_ids, file_query,
    finish_search, inject_latched_catalog_item, plugin_query, resolve_frecency_catalog_items,
    status_hint, system_query,
};
use super::route::{QueryRoute, route_for};
use super::tiers::{
    TIER_PREFIX_APP_OR_TRIGGER, TIER_WEB_FALLBACK, apply_global_tiers, direct_url_item,
};
use super::{SparkEngine, scoped_latch_key};
use crate::context_rank::{SummonContext, build_lazy_empty_state_items};
use crate::files::{browse_path_with_pin, equivalent_paths};
use crate::model::{QueryContext, QueryResponse, SearchItem, TriggerBadge};

pub(super) const GLOBAL_FILE_LIMIT: usize = 6;
const EMPTY_STATE_FRECENCY_LIMIT: usize = 4;

pub(super) struct FinalizeRankedSearch<'a> {
    pub(super) engine: &'a SparkEngine,
    pub(super) context: &'a QueryContext,
    pub(super) trimmed: &'a str,
    pub(super) badge: Option<TriggerBadge>,
    pub(super) route: QueryRoute,
    pub(super) items: Vec<SearchItem>,
    pub(super) limit: usize,
    pub(super) cancelled: bool,
    pub(super) summon_ctx: &'a SummonContext,
}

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
        return empty_query_response(engine, generation, limit, summon_ctx, cancel.is_cancelled());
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
                let terms = context.terms.clone();
                let warm = Arc::clone(&engine.warm_files);
                let file_cancel = cancel.clone();
                engine.fanout(&mut tasks, cancel.clone(), async move {
                    let found = file_query(terms.clone(), limit, file_cancel.clone()).await;
                    if !file_cancel.is_cancelled() {
                        store_warm_files(&warm, &terms, limit, &found);
                    }
                    found
                });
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
            let calc_item = engine
                .is_core_plugin_enabled("calculator")
                .then(|| engine.calculator.evaluate(&terms))
                .flatten();
            let explicit_calc = (raw_query.trim_start().starts_with('=')
                || terms.trim_start().starts_with('='))
                && calc_item.is_some();
            if let Some(item) = calc_item {
                items.push(item);
            }
            if !explicit_calc {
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
                    let file_terms = terms.clone();
                    let file_limit = limit.min(GLOBAL_FILE_LIMIT);
                    let warm = Arc::clone(&engine.warm_files);
                    let file_cancel = cancel.clone();
                    engine.fanout(&mut tasks, cancel.clone(), async move {
                        let found =
                            file_query(file_terms.clone(), file_limit, file_cancel.clone()).await;
                        if !file_cancel.is_cancelled() {
                            store_warm_files(&warm, &file_terms, file_limit, &found);
                        }
                        found
                    });
                }
                if let Some(url_item) = direct_url_item(&terms) {
                    items.push(url_item);
                }
                engine.fanout(
                    &mut tasks,
                    cancel.clone(),
                    plugin_query(Arc::clone(&engine.plugins), context.clone(), cancel.clone()),
                );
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

    finalize_ranked_response(FinalizeRankedSearch {
        engine,
        context: &context,
        trimmed,
        badge,
        route,
        items,
        limit,
        cancelled,
        summon_ctx,
    })
}

pub(super) fn finalize_ranked_response(params: FinalizeRankedSearch<'_>) -> QueryResponse {
    let FinalizeRankedSearch {
        engine,
        context,
        trimmed,
        badge,
        route,
        mut items,
        limit,
        cancelled,
        summon_ctx,
    } = params;
    let latch_key = scoped_latch_key(context);
    let latched_id = engine.frecency.latched_item(&latch_key);
    if !cancelled && matches!(route, QueryRoute::Global) {
        inject_latched_catalog_item(&engine.apps, latched_id.as_deref(), &mut items);
        let exact_ql_snip =
            exact_quicklink_and_snippet_ids(&engine.config_dir, &items, &context.terms);
        apply_global_tiers(
            &mut items,
            &context.terms,
            latched_id.as_deref(),
            &exact_ql_snip,
        );
        let top_score = items.iter().map(|item| item.score).max().unwrap_or(0);
        if engine.is_core_plugin_enabled("web-search")
            && (items.is_empty() || top_score < TIER_PREFIX_APP_OR_TRIGGER)
        {
            for mut fallback in engine.web_search.fallback_items(trimmed) {
                fallback.score = TIER_WEB_FALLBACK + fallback.score.clamp(0, 5_000);
                items.push(fallback);
            }
        }
    } else if items.is_empty()
        && !cancelled
        && engine.is_core_plugin_enabled("web-search")
        && matches!(route, QueryRoute::Plugin)
    {
        items.extend(engine.web_search.fallback_items(trimmed));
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
    let usage = engine.frecency.usage_counts();
    let mut response = finish_search(FinishSearch {
        generation: context.generation,
        trigger_badge: badge,
        items,
        limit,
        cancelled,
        route,
        query_terms: &context.terms,
        latched_id: latched_id.as_deref(),
        usage_counts: &usage,
    });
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

pub(super) fn empty_query_response(
    engine: &SparkEngine,
    generation: u64,
    limit: usize,
    summon_ctx: &SummonContext,
    cancelled: bool,
) -> QueryResponse {
    if limit == 0 || cancelled {
        return QueryResponse {
            generation,
            trigger_badge: None,
            items: Vec::new(),
            status_hint: if cancelled {
                crate::i18n::t("shell.cancelled")
            } else {
                String::new()
            },
        };
    }
    let triggers = engine.plugins.cached_static_triggers();
    let snippets_enabled = triggers
        .iter()
        .any(|meta| meta.plugin_id == "snippets" || meta.trigger.eq_ignore_ascii_case("snip"));
    let top_ids = engine.frecency.top_item_ids(EMPTY_STATE_FRECENCY_LIMIT * 2);
    let recent = resolve_frecency_catalog_items(
        &engine.apps,
        top_ids,
        &triggers,
        EMPTY_STATE_FRECENCY_LIMIT,
    );
    let mut items = build_lazy_empty_state_items(
        summon_ctx,
        &triggers,
        engine.is_core_plugin_enabled("clipboard"),
        snippets_enabled,
        engine.is_core_plugin_enabled("files"),
        &recent,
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
            crate::i18n::t("shell.textInputFocusedHint")
        } else {
            crate::i18n::format(
                "shell.quickActionsCount",
                &[("count", crate::i18n::FormatValue::from(items.len() as i64))],
            )
        };
    QueryResponse {
        generation,
        trigger_badge: None,
        items,
        status_hint,
    }
}
