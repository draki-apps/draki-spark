use spark_plugin_guest::{HostApi, QueryInput, ResultItem};

use crate::discover::discover_ports;
use crate::items::{guide_item, items_from_ports};
use crate::model::{keyword_tail, matches_global_query, normalize_ws};

pub(crate) fn query_with(
    host: &impl HostApi,
    input: QueryInput,
) -> Result<Vec<ResultItem>, String> {
    if host.is_canceled() {
        return Ok(Vec::new());
    }
    let trigger = normalized_trigger(&input);
    let triggered = trigger.is_some_and(|value| value.eq_ignore_ascii_case("port"));
    if trigger.is_some() && !triggered {
        return Ok(Vec::new());
    }
    if !triggered && !matches_global_query(search_text(&input)) {
        return Ok(Vec::new());
    }
    let os = match host.get_context() {
        Ok(context) => context.os,
        Err(err) => {
            if host.is_canceled() {
                return Ok(Vec::new());
            }
            return Ok(vec![guide_item("Unable to list listening ports", &err)]);
        }
    };
    if host.is_canceled() {
        return Ok(Vec::new());
    }
    let rows = match discover_ports(host, &os) {
        Ok(rows) => rows,
        Err(err) => {
            if host.is_canceled() || err.to_ascii_lowercase().contains("cancel") {
                return Ok(Vec::new());
            }
            return Ok(vec![guide_item("Unable to list listening ports", &err)]);
        }
    };
    if host.is_canceled() {
        return Ok(Vec::new());
    }
    let limit = usize::try_from(input.limit).unwrap_or(usize::MAX);
    Ok(items_from_ports(&rows, &query_filter(&input), limit))
}

fn query_filter(input: &QueryInput) -> String {
    let text = search_text(input);
    if normalized_trigger(input).is_none() && matches_global_query(text) {
        let normalized = normalize_ws(text).to_ascii_lowercase();
        return keyword_tail(&normalized).unwrap_or("").to_owned();
    }
    text.to_owned()
}

fn normalized_trigger(input: &QueryInput) -> Option<&str> {
    input
        .trigger
        .as_deref()
        .map(str::trim)
        .filter(|trigger| !trigger.is_empty())
}

fn search_text(input: &QueryInput) -> &str {
    if normalized_trigger(input).is_some() {
        input.terms.trim()
    } else {
        let terms = input.terms.trim();
        if terms.is_empty() {
            input.raw_query.trim()
        } else {
            terms
        }
    }
}
