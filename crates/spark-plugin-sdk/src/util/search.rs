use std::cmp::Ordering;

use nucleo_matcher::pattern::{CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Config, Matcher, Utf32Str};
use spark_core::{QueryContext, SearchItem};

use super::effective_limit;

/// When a keyword trigger is active, only the text after the trigger is searchable.
pub fn normalized_trigger(ctx: &QueryContext) -> Option<&str> {
    ctx.trigger
        .as_deref()
        .map(str::trim)
        .filter(|trigger| !trigger.is_empty())
}

pub fn search_text(ctx: &QueryContext) -> &str {
    if normalized_trigger(ctx).is_some() {
        ctx.terms.trim()
    } else {
        let terms = ctx.terms.trim();
        if terms.is_empty() {
            ctx.raw_query.trim()
        } else {
            terms
        }
    }
}

/// Checks whether `haystack` contains `needle` using ASCII case-insensitive matching
/// with zero heap allocations.
///
/// Safe on arbitrary UTF-8 because UTF-8 multi-byte codepoint bytes (`>= 0x80`) never
/// overlap with ASCII alphabetic bytes (`0x41..=0x5A`, `0x61..=0x7A`).
#[inline]
pub fn contains_ascii_case_insensitive(haystack: &str, needle: &str) -> bool {
    let needle_bytes = needle.as_bytes();
    if needle_bytes.is_empty() {
        return true;
    }
    let hay_bytes = haystack.as_bytes();
    if needle_bytes.len() > hay_bytes.len() {
        return false;
    }
    let first_lower = needle_bytes[0].to_ascii_lowercase();
    let first_upper = needle_bytes[0].to_ascii_uppercase();
    let rest = &needle_bytes[1..];
    let last_start = hay_bytes.len() - needle_bytes.len();
    let mut idx = 0;
    while idx <= last_start {
        let byte = hay_bytes[idx];
        if (byte == first_lower || byte == first_upper)
            && hay_bytes[idx + 1..idx + needle_bytes.len()].eq_ignore_ascii_case(rest)
        {
            return true;
        }
        idx += 1;
    }
    false
}

/// Compares two UTF-8 strings lexicographically by ASCII-lowercased bytes with zero allocations.
#[inline]
pub fn cmp_ascii_case_insensitive(left: &str, right: &str) -> Ordering {
    left.bytes()
        .map(|byte| byte.to_ascii_lowercase())
        .cmp(right.bytes().map(|byte| byte.to_ascii_lowercase()))
}

pub struct Scorer {
    matcher: Matcher,
    pattern: Pattern,
    needle: Box<str>,
    utf32_buf: Vec<char>,
    empty: bool,
}

impl Scorer {
    pub fn new(query: &str) -> Self {
        let trimmed = query.trim();
        let empty = trimmed.is_empty();
        Self {
            matcher: Matcher::new(Config::DEFAULT),
            pattern: Pattern::parse(trimmed, CaseMatching::Smart, Normalization::Smart),
            needle: Box::from(trimmed),
            utf32_buf: Vec::new(),
            empty,
        }
    }

    pub fn score(&mut self, fields: &[&str]) -> Option<i64> {
        if self.empty {
            return Some(1);
        }
        let mut best: Option<u32> = None;
        for field in fields {
            let field = field.trim();
            if field.is_empty() {
                continue;
            }
            self.utf32_buf.clear();
            let haystack = Utf32Str::new(field, &mut self.utf32_buf);
            if let Some(score) = self.pattern.score(haystack, &mut self.matcher) {
                best = Some(best.map_or(score, |current| current.max(score)));
            } else if contains_ascii_case_insensitive(field, &self.needle) {
                best = Some(best.map_or(50, |current| current.max(50)));
            }
        }
        best.map(i64::from)
    }
}

pub fn sort_items(items: &mut [SearchItem]) {
    items.sort_by(|left, right| {
        right
            .score
            .cmp(&left.score)
            .then_with(|| cmp_ascii_case_insensitive(&left.title, &right.title))
            .then_with(|| left.id.cmp(&right.id))
    });
}

pub fn finalize(mut items: Vec<SearchItem>, limit: usize) -> Vec<SearchItem> {
    sort_items(&mut items);
    items.truncate(effective_limit(limit));
    items
}
