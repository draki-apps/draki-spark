use super::discovery::plugin_discovery_items;
use super::providers::{read_apps, resolve_frecency_catalog_items, status_hint};
use super::route::{QueryRoute, classify_light, route_for};
use super::search::{FinalizeRankedSearch, GLOBAL_FILE_LIMIT, finalize_ranked_response};
use super::tiers::direct_url_item;
use super::warm_cache::{cached_warm_files, has_warm_files};
use super::{MAX_LOCAL_QUERY_BYTES, SparkEngine, clamp_query_utf8, has_explicit_calc_prefix};
use crate::context_rank::{SummonContext, build_lazy_empty_state_items};
use crate::model::{QueryResponse, SearchItem};
use crate::system::search_system_commands;

const EMPTY_STATE_FRECENCY_LIMIT: usize = 4;

#[inline]
pub(super) fn has_at_least_two_chars(s: &str) -> bool {
    let mut chars = s.chars();
    chars.next().is_some() && chars.next().is_some()
}

pub(super) fn needs_async_tier2(engine: &SparkEngine, raw_query: &str, limit: usize) -> bool {
    let trimmed = raw_query.trim();
    if trimmed.is_empty() || limit == 0 {
        return false;
    }
    let (route, _, terms) = classify_light(engine, trimmed);
    match route {
        QueryRoute::Web => false,
        QueryRoute::Clipboard => engine.is_core_plugin_enabled("clipboard"),
        QueryRoute::Browse => engine.is_core_plugin_enabled("files"),
        QueryRoute::FileSearch => {
            engine.is_core_plugin_enabled("files")
                && !has_warm_files(&engine.warm_files, terms, limit)
        }
        QueryRoute::Plugin => true,
        QueryRoute::Global => {
            if has_explicit_calc_prefix(trimmed) && engine.evaluate_calc_cached(terms).is_some() {
                return false;
            }
            let file_limit = limit.min(GLOBAL_FILE_LIMIT);
            let bounded_terms = clamp_query_utf8(terms.trim(), MAX_LOCAL_QUERY_BYTES).trim();
            let needs_files = engine.is_core_plugin_enabled("files")
                && terms.len() <= MAX_LOCAL_QUERY_BYTES
                && has_at_least_two_chars(bounded_terms)
                && !has_warm_files(&engine.warm_files, bounded_terms, file_limit);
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
        let generation = engine.begin_instant_generation();
        return Some(empty_query_response(
            engine, generation, limit, summon_ctx, false,
        ));
    }

    let (mut context, badge) = engine.parse_query(raw_query, 0, limit);
    let route = route_for(context.trigger.as_deref(), badge.as_ref());
    if limit == 0 {
        let generation = engine.begin_instant_generation();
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
            let bounded = clamp_query_utf8(trimmed, MAX_LOCAL_QUERY_BYTES);
            if engine.is_core_plugin_enabled("web-search")
                && let Some((_, item)) = engine.web_search.match_trigger(bounded)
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
            let bounded = clamp_query_utf8(trimmed, MAX_LOCAL_QUERY_BYTES);
            if engine.is_core_plugin_enabled("web-search")
                && let Some((_, item)) = engine.web_search.match_trigger(bounded)
            {
                vec![item]
            } else {
                return None;
            }
        }
        QueryRoute::Global => {
            let terms = context.terms.as_str();
            let calc_item = engine.evaluate_calc_cached(terms);
            if (has_explicit_calc_prefix(trimmed) || has_explicit_calc_prefix(terms))
                && let Some(calc_item) = calc_item
            {
                vec![calc_item]
            } else {
                let bounded_terms = clamp_query_utf8(terms.trim(), MAX_LOCAL_QUERY_BYTES).trim();
                let mut global_items = read_apps(&engine.apps).search(bounded_terms, limit);
                global_items.extend(search_system_commands(bounded_terms, limit));
                if engine.is_core_plugin_enabled("files")
                    && terms.len() <= MAX_LOCAL_QUERY_BYTES
                    && has_at_least_two_chars(bounded_terms)
                    && let Some(warm) = cached_warm_files(
                        &engine.warm_files,
                        bounded_terms,
                        limit.min(GLOBAL_FILE_LIMIT),
                    )
                {
                    global_items.extend(warm);
                }
                if let Some(url_item) = direct_url_item(terms) {
                    global_items.push(url_item);
                }
                if let Some(calc_item) = calc_item {
                    global_items.push(calc_item);
                }
                if has_at_least_two_chars(bounded_terms) {
                    let triggers = engine.plugins.cached_static_triggers();
                    global_items.extend(plugin_discovery_items(&triggers, bounded_terms));
                }
                global_items
            }
        }
    };

    let generation = engine.begin_instant_generation();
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
    let top_ids = engine
        .frecency
        .shared_top_item_ids(EMPTY_STATE_FRECENCY_LIMIT * 2);
    let recent = resolve_frecency_catalog_items(
        &engine.apps,
        &top_ids,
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
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone()
    {
        return crate::permissions::missing_from_statuses(required, &statuses);
    }
    let _ = engine;
    crate::permissions::missing_required_os_permissions(required)
}
