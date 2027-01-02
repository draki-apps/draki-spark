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

struct PreparedQuery<'a> {
    raw: &'a str,
    lower: String,
    tag_query: String,
    has_hash_prefix: bool,
    has_cjk: bool,
    pattern: Pattern,
    tag_pattern: Option<Pattern>,
}

impl<'a> PreparedQuery<'a> {
    fn new(raw: &'a str) -> Self {
        let lower = raw.to_lowercase();
        let has_hash_prefix = raw.starts_with('#');
        let tag_slice = lower.trim_start_matches('#');
        let tag_pattern = if has_hash_prefix && !tag_slice.is_empty() {
            Some(Pattern::parse(
                tag_slice,
                CaseMatching::Smart,
                Normalization::Smart,
            ))
        } else {
            None
        };
        Self {
            raw,
            has_cjk: raw.chars().any(is_cjk_char),
            pattern: Pattern::parse(raw, CaseMatching::Smart, Normalization::Smart),
            tag_query: tag_slice.to_string(),
            lower,
            has_hash_prefix,
            tag_pattern,
        }
    }
}

fn normalize_tag_needle(tag_filter: Option<&str>) -> Option<&str> {
    let trimmed = tag_filter.map(str::trim)?;
    let stripped = trimmed.trim_start_matches('#').trim();
    (!stripped.is_empty()).then_some(stripped)
}

/// Zero-allocation check whether `tags` satisfy an optional `#tag` or `nested/tag` filter.
pub(super) fn matches_tag_needle(tags: &[String], needle: Option<&str>) -> bool {
    let Some(needle) = needle else {
        return true;
    };
    let nlen = needle.len();
    tags.iter().any(|tag| {
        tag.eq_ignore_ascii_case(needle)
            || (tag.len() > nlen
                && tag.as_bytes()[nlen] == b'/'
                && tag[..nlen].eq_ignore_ascii_case(needle))
    })
}

/// In-memory instant filter & ranker over cached `NoteSummary` items without touching disk.
pub fn filter_note_summaries(
    summaries: &[NoteSummary],
    filter_query: Option<&str>,
    tag_filter: Option<&str>,
) -> Vec<NoteSummary> {
    let needle = normalize_tag_needle(tag_filter);
    let Some(query) = filter_query.map(str::trim).filter(|q| !q.is_empty()) else {
        let mut sorted: Vec<NoteSummary> = summaries
            .iter()
            .filter(|note| matches_tag_needle(&note.tags, needle))
            .cloned()
            .collect();
        sort_unscored(&mut sorted);
        return sorted;
    };

    let prepared = PreparedQuery::new(query);
    let mut config = Config::DEFAULT;
    config.prefer_prefix = true;
    let mut matcher = Matcher::new(config);
    let mut buffer = Vec::new();

    let mut scored: Vec<(&NoteSummary, i64)> = summaries
        .iter()
        .filter(|note| matches_tag_needle(&note.tags, needle))
        .filter_map(|note| {
            let score = score_summary(note, &prepared, &mut matcher, &mut buffer)?;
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
    scored.into_iter().map(|(note, _)| note.clone()).collect()
}

/// Filters and ranks owned `summaries`: pinned notes sort first, followed by fuzzy match score
/// (when `filter_query` is non-empty) and `modified_ms` descending.
pub(super) fn filter_and_sort_summaries(
    summaries: Vec<NoteSummary>,
    filter_query: Option<&str>,
    tag_filter: Option<&str>,
) -> Vec<NoteSummary> {
    let needle = normalize_tag_needle(tag_filter);
    let tag_filtered: Vec<NoteSummary> = summaries
        .into_iter()
        .filter(|note| matches_tag_needle(&note.tags, needle))
        .collect();

    let Some(query) = filter_query.map(str::trim).filter(|q| !q.is_empty()) else {
        let mut sorted = tag_filtered;
        sort_unscored(&mut sorted);
        return sorted;
    };

    let prepared = PreparedQuery::new(query);
    let mut config = Config::DEFAULT;
    config.prefer_prefix = true;
    let mut matcher = Matcher::new(config);
    let mut buffer = Vec::new();

    let mut scored: Vec<(NoteSummary, i64)> = tag_filtered
        .into_iter()
        .filter_map(|note| {
            let score = score_summary(&note, &prepared, &mut matcher, &mut buffer)?;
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

fn sort_unscored(notes: &mut [NoteSummary]) {
    notes.sort_by(|left, right| {
        right
            .pinned
            .cmp(&left.pinned)
            .then_with(|| right.modified_ms.cmp(&left.modified_ms))
            .then_with(|| left.id.cmp(&right.id))
    });
}

fn score_summary(
    note: &NoteSummary,
    query: &PreparedQuery<'_>,
    matcher: &mut Matcher,
    buffer: &mut Vec<char>,
) -> Option<i64> {
    let stem = note.id.strip_suffix(".md").unwrap_or(&note.id);
    let title_score = nucleo_score(&note.title, &query.pattern, matcher, buffer);
    let stem_score = nucleo_score(stem, &query.pattern, matcher, buffer);
    let preview_score = nucleo_score(&note.preview, &query.pattern, matcher, buffer);

    let mut best_tag_score: Option<u32> = None;
    let mut exact_tag = false;
    if query.has_hash_prefix && query.tag_query.is_empty() && !note.tags.is_empty() {
        best_tag_score = Some(100);
    } else {
        let tag_pat = query.tag_pattern.as_ref().unwrap_or(&query.pattern);
        for tag in &note.tags {
            if !query.tag_query.is_empty() && str_eq_ci(tag, &query.tag_query) {
                exact_tag = true;
            }
            if let Some(score) = nucleo_score(tag, tag_pat, matcher, buffer) {
                best_tag_score = Some(best_tag_score.map_or(score, |prev| prev.max(score)));
            }
        }
    }

    let camel_hit = AppIndex::matches_camel_acronym(&note.title, query.raw)
        || AppIndex::matches_camel_acronym(stem, query.raw);
    let pinyin_hit = pinyin_matches(&note.title, query.raw)
        || note.tags.iter().any(|tag| pinyin_matches(tag, query.raw));
    let cjk_hit = query.has_cjk
        && (contains_ci(&note.title, &query.lower)
            || contains_ci(&note.preview, &query.lower)
            || (!query.tag_query.is_empty()
                && note
                    .tags
                    .iter()
                    .any(|tag| contains_ci(tag, &query.tag_query))));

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
    if str_eq_ci(&note.title, &query.lower) {
        total += EXACT_TITLE_BONUS;
    } else if str_starts_with_ci(&note.title, &query.lower) {
        total += PREFIX_TITLE_BONUS;
    } else if has_word_boundary_prefix_ci(&note.title, &query.lower) {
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

fn str_eq_ci(text: &str, lower_needle: &str) -> bool {
    if text.is_ascii() && lower_needle.is_ascii() {
        return text.eq_ignore_ascii_case(lower_needle);
    }
    text.chars()
        .flat_map(char::to_lowercase)
        .eq(lower_needle.chars())
}

fn str_starts_with_ci(text: &str, lower_prefix: &str) -> bool {
    if text.is_ascii() && lower_prefix.is_ascii() {
        return text.len() >= lower_prefix.len()
            && text[..lower_prefix.len()].eq_ignore_ascii_case(lower_prefix);
    }
    let mut chars = text.chars().flat_map(char::to_lowercase);
    for expected in lower_prefix.chars() {
        if chars.next() != Some(expected) {
            return false;
        }
    }
    true
}

fn contains_ci(haystack: &str, lower_needle: &str) -> bool {
    if lower_needle.is_empty() || haystack.len() < lower_needle.len() {
        return false;
    }
    haystack
        .char_indices()
        .any(|(idx, _)| str_starts_with_ci(&haystack[idx..], lower_needle))
}

fn has_word_boundary_prefix_ci(text: &str, query_lower: &str) -> bool {
    text.split(|ch: char| !ch.is_alphanumeric())
        .any(|word| !word.is_empty() && str_starts_with_ci(word, query_lower))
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
