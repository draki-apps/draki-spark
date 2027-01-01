//! Top-query parsing, including exact global keywords.

use spark_plugin_guest::QueryInput;

use super::model::{GLOBAL_QUERIES, SortMode, TopQuery};

pub(crate) fn search_text(input: &QueryInput) -> &str {
    if input
        .trigger
        .as_deref()
        .is_some_and(|trigger| !trigger.trim().is_empty())
    {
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

pub(crate) fn matches_global_query(query: &str) -> bool {
    let normalized = normalize_global(query);
    !normalized.is_empty()
        && GLOBAL_QUERIES
            .iter()
            .any(|candidate| *candidate == normalized)
}

pub(crate) fn query_from_input(input: &QueryInput) -> TopQuery {
    let text = search_text(input);
    let triggered = input
        .trigger
        .as_deref()
        .is_some_and(|trigger| !trigger.trim().is_empty());
    if !triggered && matches_global_query(text) {
        return TopQuery {
            sort: global_sort_mode(text),
            filter: String::new(),
        };
    }
    parse_top_query(text)
}

pub(crate) fn parse_top_query(text: &str) -> TopQuery {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return TopQuery {
            sort: SortMode::Cpu,
            filter: String::new(),
        };
    }
    let (head, rest) = split_head(trimmed);
    match sort_mode_keyword(head) {
        Some(sort) => TopQuery {
            sort,
            filter: rest.trim().to_owned(),
        },
        None => TopQuery {
            sort: SortMode::Cpu,
            filter: trimmed.to_owned(),
        },
    }
}

fn global_sort_mode(query: &str) -> SortMode {
    let normalized = normalize_global(query);
    if normalized.contains("内存") || normalized.contains("mem") {
        SortMode::Memory
    } else {
        SortMode::Cpu
    }
}

fn normalize_global(query: &str) -> String {
    query
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_ascii_lowercase()
}

fn split_head(text: &str) -> (&str, &str) {
    text.split_once(char::is_whitespace).unwrap_or((text, ""))
}

fn sort_mode_keyword(token: &str) -> Option<SortMode> {
    match token.to_ascii_lowercase().as_str() {
        "cpu" => Some(SortMode::Cpu),
        "mem" | "ram" | "memory" | "内存" => Some(SortMode::Memory),
        "pid" => Some(SortMode::Pid),
        _ => None,
    }
}
