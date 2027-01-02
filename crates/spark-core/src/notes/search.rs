use nucleo_matcher::pattern::{CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Config, Matcher, Utf32Str};

use super::markdown::is_cjk_char;
use super::model::NoteSummary;
use crate::apps::AppIndex;
use crate::pinyin::{MatchClass, MatchMode};

const EXACT_TITLE_BONUS: i64 = 5_000;
const PREFIX_TITLE_BONUS: i64 = 2_500;
const WORD_BOUNDARY_BONUS: i64 = 1_600;
const CAMEL_ACRONYM_BONUS: i64 = 1_400;
const EXACT_TAG_BONUS: i64 = 2_000;
const TAG_MATCH_BONUS: i64 = 1_100;
const PINYIN_BONUS: i64 = 1_000;

/// Checks whether `tags` satisfy an optional `#tag` or `nested/tag` filter.
pub(super) fn matches_tag_filter(tags: &[String], tag_filter: Option<&str>) -> bool {
    let Some(raw) = tag_filter.map(str::trim).filter(|s| !s.is_empty()) else {
        return true;
    };
    let needle = raw.trim_start_matches('#').trim().to_ascii_lowercase();
    if needle.is_empty() {
        return true;
    }
    let nested_prefix = format!("{needle}/");
    tags.iter().any(|tag| {
        let lower = tag.to_ascii_lowercase();
        lower == needle || lower.starts_with(&nested_prefix)
    })
}

/// Filters and ranks `summaries`: pinned notes always sort first, followed by fuzzy match score
/// (when `filter_query` is non-empty) and `modified_ms` descending.
pub(super) fn filter_and_sort_summaries(
    summaries: Vec<NoteSummary>,
    filter_query: Option<&str>,
    tag_filter: Option<&str>,
) -> Vec<NoteSummary> {
    let tag_filtered: Vec<NoteSummary> = summaries
        .into_iter()
        .filter(|note| matches_tag_filter(&note.tags, tag_filter))
        .collect();

    let Some(query) = filter_query.map(str::trim).filter(|q| !q.is_empty()) else {
        let mut sorted = tag_filtered;
        sorted.sort_by(|left, right| {
            right
                .pinned
                .cmp(&left.pinned)
                .then_with(|| right.modified_ms.cmp(&left.modified_ms))
                .then_with(|| left.id.cmp(&right.id))
        });
        return sorted;
    };

    let pattern = Pattern::parse(query, CaseMatching::Smart, Normalization::Smart);
    let mut config = Config::DEFAULT;
    config.prefer_prefix = true;
    let mut matcher = Matcher::new(config);
    let mut buffer = Vec::new();

    let mut scored: Vec<(NoteSummary, i64)> = tag_filtered
        .into_iter()
        .filter_map(|note| {
            let score = score_summary(&note, query, &pattern, &mut matcher, &mut buffer)?;
            Some((note, score))
        })
        .collect();

    scored.sort_by(|(left, left_score), (right, right_score)| {
        right
            .pinned
            .cmp(&left.pinned)
            .then_with(|| right_score.cmp(left_score))
            .then_with(|| right.modified_ms.cmp(&left.modified_ms))
            .then_with(|| left.id.cmp(&right.id))
    });
    scored.into_iter().map(|(note, _)| note).collect()
}

fn score_summary(
    note: &NoteSummary,
    query: &str,
    pattern: &Pattern,
    matcher: &mut Matcher,
    buffer: &mut Vec<char>,
) -> Option<i64> {
    let query_lower = query.to_lowercase();
    let tag_query = query_lower.trim_start_matches('#');
    let stem = note.id.strip_suffix(".md").unwrap_or(&note.id);

    let title_score = nucleo_score(&note.title, pattern, matcher, buffer);
    let stem_score = nucleo_score(stem, pattern, matcher, buffer);
    let preview_score = nucleo_score(&note.preview, pattern, matcher, buffer);
    let mut best_tag_score: Option<u32> = None;
    let mut exact_tag = false;
    for tag in &note.tags {
        if tag.eq_ignore_ascii_case(tag_query) {
            exact_tag = true;
        }
        let hashed = format!("#{tag}");
        if let Some(score) = nucleo_score(&hashed, pattern, matcher, buffer)
            .or_else(|| nucleo_score(tag, pattern, matcher, buffer))
        {
            best_tag_score = Some(best_tag_score.map_or(score, |prev| prev.max(score)));
        }
    }

    let camel_hit = AppIndex::matches_camel_acronym(&note.title, query)
        || AppIndex::matches_camel_acronym(stem, query);
    let pinyin_hit = pinyin_matches(&note.title, query)
        || note.tags.iter().any(|tag| pinyin_matches(tag, query));
    let cjk_hit = query.chars().any(is_cjk_char)
        && (note.title.to_lowercase().contains(&query_lower)
            || note.preview.to_lowercase().contains(&query_lower)
            || note
                .tags
                .iter()
                .any(|tag| tag.to_lowercase().contains(tag_query)));

    let raw_best = [
        title_score.map(|s| i64::from(s) + 300),
        best_tag_score.map(|s| i64::from(s) + TAG_MATCH_BONUS),
        stem_score.map(|s| i64::from(s) + 150),
        preview_score.map(i64::from),
    ]
    .into_iter()
    .flatten()
    .max();

    if raw_best.is_none() && !exact_tag && !camel_hit && !pinyin_hit && !cjk_hit {
        return None;
    }

    let mut total = raw_best.unwrap_or(100);
    let title_lower = note.title.to_lowercase();
    if title_lower == query_lower {
        total += EXACT_TITLE_BONUS;
    } else if title_lower.starts_with(&query_lower) {
        total += PREFIX_TITLE_BONUS;
    } else if has_word_boundary_prefix(&title_lower, &query_lower) {
        total += WORD_BOUNDARY_BONUS;
    }
    if camel_hit {
        total += CAMEL_ACRONYM_BONUS;
    }
    if exact_tag {
        total += EXACT_TAG_BONUS;
    }
    if pinyin_hit {
        total += PINYIN_BONUS;
    }
    Some(total)
}

fn nucleo_score(
    field: &str,
    pattern: &Pattern,
    matcher: &mut Matcher,
    buffer: &mut Vec<char>,
) -> Option<u32> {
    if field.is_empty() {
        return None;
    }
    pattern.score(Utf32Str::new(field, buffer), matcher)
}

fn has_word_boundary_prefix(text_lower: &str, query_lower: &str) -> bool {
    text_lower
        .split(|ch: char| !ch.is_alphanumeric())
        .any(|word| !word.is_empty() && word.starts_with(query_lower))
}

fn pinyin_matches(field: &str, query: &str) -> bool {
    if !field.chars().any(is_cjk_char) || (query.is_ascii() && query.len() < 2) {
        return false;
    }
    matches!(
        crate::pinyin::match_name(field, query, MatchMode::Browse),
        Some(MatchClass::ExactPrefix | MatchClass::FullPinyin | MatchClass::Initials)
    )
}
