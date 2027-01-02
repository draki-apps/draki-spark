//! Multi-term boundary-aware scoring, URL validation, and canonical URL deduplication.

use std::borrow::Cow;
use std::collections::HashMap;

use spark_plugin_guest::{ActionKind, ResultItem, Scorer, item_action};

use crate::Bookmark;

const DEFAULT_LIMIT: usize = 100;
const MAX_LIMIT: usize = 200;
const MAX_TERMS: usize = 8;
const MAX_TITLE_CHARS: usize = 160;
const MAX_FOLDER_CHARS: usize = 80;

pub(crate) fn is_http_url(raw: &str) -> bool {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.chars().any(|ch| {
            ch.is_control() || ch.is_whitespace() || matches!(ch, '\u{2028}' | '\u{2029}')
        })
    {
        return false;
    }
    let Some((scheme, rest)) = trimmed.split_once("://") else {
        return false;
    };
    if !scheme.eq_ignore_ascii_case("http") && !scheme.eq_ignore_ascii_case("https") {
        return false;
    }
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host = authority
        .rsplit_once('@')
        .map_or(authority, |(_, host)| host);
    !host.is_empty() && !host.starts_with(':')
}

pub(crate) fn canonical_url(raw: &str) -> Option<String> {
    if !is_http_url(raw) {
        return None;
    }
    let trimmed = raw.trim();
    let without_frag = trimmed.split('#').next().unwrap_or(trimmed);
    let (scheme_raw, after_scheme) = without_frag.split_once("://")?;
    let scheme = scheme_raw.to_ascii_lowercase();
    let (authority_raw, path_and_query) = match after_scheme.find(['/', '?']) {
        Some(idx) => (&after_scheme[..idx], &after_scheme[idx..]),
        None => (after_scheme, ""),
    };
    if authority_raw.contains('@') {
        return None;
    }
    let authority_lower = authority_raw.to_ascii_lowercase();
    let default_port = if scheme == "https" { ":443" } else { ":80" };
    let host = authority_lower
        .strip_suffix(default_port)
        .unwrap_or(&authority_lower)
        .trim_end_matches('.');
    if host.is_empty() {
        return None;
    }
    let (path_raw, query_opt) = match path_and_query.split_once('?') {
        Some((p, q)) => (p, Some(q)),
        None => (path_and_query, None),
    };
    let clean_path = if path_raw.is_empty() || path_raw == "/" {
        ""
    } else {
        path_raw.trim_end_matches('/')
    };
    let mut out = format!("{scheme}://{host}{clean_path}");
    if let Some(q) = query_opt.filter(|q| !q.is_empty()) {
        out.push('?');
        out.push_str(q);
    }
    Some(out)
}

pub(crate) fn url_domain(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    authority.split(':').next().unwrap_or(authority)
}

pub(crate) fn sanitize_text(text: &str, max_chars: usize) -> String {
    if max_chars == 0 {
        return String::new();
    }
    let mut out = String::with_capacity(text.len().min(max_chars.saturating_mul(4)));
    let mut pending_space = false;
    let mut count = 0_usize;
    for ch in text.chars() {
        let is_ws = ch.is_control() || ch.is_whitespace() || matches!(ch, '\u{2028}' | '\u{2029}');
        if is_ws {
            if !out.is_empty() {
                pending_space = true;
            }
            continue;
        }
        if pending_space {
            if count >= max_chars {
                out.pop();
                out.push('…');
                return out;
            }
            out.push(' ');
            count += 1;
            pending_space = false;
        }
        if count >= max_chars {
            out.pop();
            out.push('…');
            return out;
        }
        out.push(ch);
        count += 1;
    }
    out
}

pub(crate) fn truncate_chars(text: &str, max_chars: usize) -> String {
    if max_chars == 0 {
        return String::new();
    }
    let keep = max_chars.saturating_sub(1);
    let mut keep_byte = 0_usize;
    for (idx, (byte_idx, _)) in text.char_indices().enumerate() {
        if idx == keep {
            keep_byte = byte_idx;
        }
        if idx == max_chars {
            let prefix = text.get(..keep_byte).unwrap_or("");
            let mut out = String::with_capacity(prefix.len() + '…'.len_utf8());
            out.push_str(prefix);
            out.push('…');
            return out;
        }
    }
    text.to_owned()
}

pub(crate) fn deduplicate(bookmarks: Vec<Bookmark>) -> Vec<Bookmark> {
    let mut index_by_url: HashMap<String, usize> = HashMap::new();
    let mut merged: Vec<Bookmark> = Vec::new();
    for mut bm in bookmarks {
        let Some(canon) = canonical_url(&bm.url) else {
            continue;
        };
        bm.title = sanitize_text(&bm.title, MAX_TITLE_CHARS);
        if bm.title.is_empty() {
            bm.title = bm.url.clone();
        }
        bm.folder = sanitize_text(&bm.folder, MAX_FOLDER_CHARS);
        if let Some(&slot) = index_by_url.get(&canon) {
            let existing = &mut merged[slot];
            existing.duplicate_count = existing.duplicate_count.saturating_add(1);
            if bm.last_used_us > existing.last_used_us {
                existing.last_used_us = bm.last_used_us;
            }
            let existing_is_url = is_http_url(&existing.title);
            let next_is_human = !bm.title.is_empty() && !is_http_url(&bm.title);
            if existing_is_url && next_is_human {
                existing.title = bm.title;
            }
            if existing.folder.is_empty() && !bm.folder.is_empty() {
                existing.folder = bm.folder;
            }
        } else {
            index_by_url.insert(canon, merged.len());
            merged.push(bm);
        }
    }
    merged
}

pub(crate) fn rank_bookmarks(bookmarks: &[Bookmark], query: &str, limit: u32) -> Vec<ResultItem> {
    let mut scorer = MultiTermScorer::new(query);
    let mut items = Vec::new();
    for (index, bookmark) in bookmarks.iter().enumerate() {
        let domain = url_domain(&bookmark.url);
        let Some(relevance) = scorer.score_fields(&[
            (&bookmark.title, 5),
            (domain, 4),
            (&bookmark.folder, 3),
            (&bookmark.url, 2),
            (&bookmark.browser, 2),
            (&bookmark.profile, 1),
        ]) else {
            continue;
        };
        let recency_days = (bookmark.last_used_us / 86_400_000_000).clamp(0, 50_000);
        let dup_bonus = i64::from(bookmark.duplicate_count.min(10)) * 50;
        let score = relevance
            .saturating_mul(100_000)
            .saturating_add(dup_bonus * 1_000)
            .saturating_add(recency_days);

        let subtitle = if bookmark.folder.is_empty() {
            bookmark.url.clone()
        } else {
            format!("{} · {}", bookmark.folder, bookmark.url)
        };
        items.push(ResultItem {
            id: format!(
                "bookmarks:{}:{}:{index}",
                bookmark.browser, bookmark.profile
            ),
            title: bookmark.title.clone(),
            subtitle,
            icon_key: "bookmark".into(),
            badge: Some(bookmark.browser.clone()),
            path: None,
            preview_text: None,
            autocomplete: None,
            score,
            primary_action: item_action(
                "open",
                "Open",
                "↩",
                ActionKind::OpenUrl,
                bookmark.url.clone(),
            ),
            secondary_actions: vec![item_action(
                "copy-url",
                "Copy URL",
                "⌘C",
                ActionKind::CopyText,
                bookmark.url.clone(),
            )],
            control: None,
        });
    }
    items.sort_by(|left, right| {
        right
            .score
            .cmp(&left.score)
            .then_with(|| left.title.cmp(&right.title))
            .then_with(|| left.id.cmp(&right.id))
    });
    let cap = if limit == 0 {
        DEFAULT_LIMIT
    } else {
        (limit as usize).min(MAX_LIMIT)
    };
    items.truncate(cap);
    items
}

struct TermQuery {
    lower: String,
    scorer: Scorer,
}

struct MultiTermScorer {
    phrase_lower: String,
    terms: Vec<TermQuery>,
}

impl MultiTermScorer {
    fn new(query: &str) -> Self {
        let trimmed = query.trim();
        let phrase_lower = trimmed.to_lowercase();
        let terms = trimmed
            .split_whitespace()
            .take(MAX_TERMS)
            .map(|term| TermQuery {
                lower: term.to_lowercase(),
                scorer: Scorer::new(term),
            })
            .collect();
        Self {
            phrase_lower,
            terms,
        }
    }

    fn score_fields(&mut self, fields: &[(&str, i64)]) -> Option<i64> {
        if self.terms.is_empty() {
            return Some(1);
        }
        let mut lowered_fields: Vec<(&str, Cow<'_, str>, i64)> = Vec::with_capacity(fields.len());
        for &(field, weight) in fields {
            let trimmed = field.trim();
            if !trimmed.is_empty() {
                lowered_fields.push((trimmed, cow_lowercase(trimmed), weight));
            }
        }
        let mut total = 0_i64;
        for term in &mut self.terms {
            let mut best = 0_i64;
            for (orig, lower, weight) in &lowered_fields {
                let raw = score_single_term(term, orig, lower);
                if raw > 0 {
                    best = best.max(raw * *weight);
                }
            }
            if best == 0 {
                return None;
            }
            total = total.saturating_add(best);
        }
        if self.terms.len() > 1
            && let Some((_, title_lower, _)) = lowered_fields.first()
            && title_lower.contains(&self.phrase_lower)
        {
            total = total.saturating_add(1_500);
        }
        Some(total)
    }
}

fn cow_lowercase(text: &str) -> Cow<'_, str> {
    if text.chars().any(char::is_uppercase) {
        Cow::Owned(text.to_lowercase())
    } else {
        Cow::Borrowed(text)
    }
}

fn score_single_term(term: &mut TermQuery, field: &str, lower: &str) -> i64 {
    if lower == term.lower {
        return 1_000;
    }
    if lower.starts_with(&term.lower) {
        return 820;
    }
    if let Some(tier) = boundary_or_substring_tier(field, lower, &term.lower) {
        return tier;
    }
    term.scorer
        .score(&[field])
        .map_or(0, |s| 100 + s.clamp(0, 300))
}

fn boundary_or_substring_tier(original: &str, lower: &str, needle: &str) -> Option<i64> {
    let mut found_substring = false;
    for (idx, _) in lower.match_indices(needle) {
        found_substring = true;
        if idx == 0 {
            return Some(820);
        }
        let matched_char = lower.get(idx..)?.chars().next()?;
        if !matched_char.is_ascii() {
            return Some(700);
        }
        let prev_lower = lower.get(..idx)?.chars().next_back()?;
        if !prev_lower.is_alphanumeric() {
            return Some(700);
        }
        if let Some(orig_prefix) = original.get(..idx)
            && let Some(orig_rest) = original.get(idx..)
            && let (Some(prev_orig), Some(curr_orig)) =
                (orig_prefix.chars().next_back(), orig_rest.chars().next())
            && prev_orig.is_ascii_lowercase()
            && curr_orig.is_ascii_uppercase()
        {
            return Some(680);
        }
    }
    found_substring.then_some(450)
}
