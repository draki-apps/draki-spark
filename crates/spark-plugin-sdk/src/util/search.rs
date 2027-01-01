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

pub struct Scorer {
    matcher: Matcher,
    pattern: Pattern,
    needle: String,
    empty: bool,
}

impl Scorer {
    pub fn new(query: &str) -> Self {
        let trimmed = query.trim();
        let empty = trimmed.is_empty();
        Self {
            matcher: Matcher::new(Config::DEFAULT),
            pattern: Pattern::parse(trimmed, CaseMatching::Smart, Normalization::Smart),
            needle: trimmed.to_ascii_lowercase(),
            empty,
        }
    }

    pub fn score(&mut self, fields: &[&str]) -> Option<i64> {
        if self.empty {
            return Some(1);
        }
        let mut best: Option<u32> = None;
        let mut buf = Vec::new();
        for field in fields {
            let field = field.trim();
            if field.is_empty() {
                continue;
            }
            buf.clear();
            let haystack = Utf32Str::new(field, &mut buf);
            if let Some(score) = self.pattern.score(haystack, &mut self.matcher) {
                best = Some(best.map_or(score, |current| current.max(score)));
            } else if field.to_ascii_lowercase().contains(&self.needle) {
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
            .then_with(|| {
                left.title
                    .to_ascii_lowercase()
                    .cmp(&right.title.to_ascii_lowercase())
            })
            .then_with(|| left.id.cmp(&right.id))
    });
}

pub fn finalize(mut items: Vec<SearchItem>, limit: usize) -> Vec<SearchItem> {
    sort_items(&mut items);
    items.truncate(effective_limit(limit));
    items
}
