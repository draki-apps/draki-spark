use std::collections::HashMap;

use spark_plugin_guest::{ActionKind, ResultItem, Scorer, item_action};

const MAX_MERGED_ENTRIES: usize = 800;
const DEFAULT_RESULT_LIMIT: usize = 50;
const MAX_RESULT_LIMIT: usize = 200;
const MAX_TERMS: usize = 8;
const MAX_TITLE_CHARS: usize = 160;

#[derive(Debug, Clone)]
pub(crate) struct Entry {
    pub browser: String,
    pub profile: String,
    pub title: String,
    pub url: String,
    pub visit_count: i64,
    pub last_visit_unix_us: i64,
}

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

fn url_domain(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    authority.split(':').next().unwrap_or(authority)
}

pub(crate) fn sanitize_title(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len().min(MAX_TITLE_CHARS * 4));
    let (mut pending_space, mut written) = (false, 0usize);
    for ch in raw.chars() {
        let ch = if ch.is_control() || matches!(ch, '\u{2028}' | '\u{2029}') {
            ' '
        } else {
            ch
        };
        if ch.is_whitespace() {
            pending_space = written > 0;
            continue;
        }
        if pending_space {
            if written + 1 >= MAX_TITLE_CHARS {
                out.push('…');
                return out;
            }
            out.push(' ');
            written += 1;
            pending_space = false;
        }
        if written >= MAX_TITLE_CHARS {
            out.pop();
            out.push('…');
            return out;
        }
        out.push(ch);
        written += 1;
    }
    out
}

pub(crate) fn truncate_chars(text: &str, max_chars: usize) -> String {
    if max_chars == 0 {
        return String::new();
    }
    if text.chars().count() <= max_chars {
        return text.to_owned();
    }
    let mut out: String = text.chars().take(max_chars.saturating_sub(1)).collect();
    out.push('…');
    out
}

pub(crate) fn items(entries: &[Entry], query: &str, limit: u32) -> Vec<ResultItem> {
    let mut scorer = MultiTermScorer::new(query);
    let mut items = Vec::new();
    for (index, entry) in entries.iter().enumerate() {
        let title = if entry.title.trim().is_empty() {
            entry.url.clone()
        } else {
            entry.title.clone()
        };
        let domain = url_domain(&entry.url);
        let Some(matched) = scorer.score_fields(&[
            (&title, 5),
            (domain, 4),
            (&entry.url, 2),
            (&entry.browser, 2),
            (&entry.profile, 1),
        ]) else {
            continue;
        };
        items.push(ResultItem {
            id: format!(
                "browser-history:{}:{}:{index}",
                entry.browser, entry.profile
            ),
            title,
            subtitle: entry.url.clone(),
            icon_key: "globe".into(),
            badge: Some(entry.browser.clone()),
            path: None,
            preview_text: None,
            autocomplete: None,
            score: blended(matched, entry.last_visit_unix_us, entry.visit_count),
            primary_action: item_action(
                "open",
                "Open",
                "↩",
                ActionKind::OpenUrl,
                entry.url.clone(),
            ),
            secondary_actions: vec![item_action(
                "copy-url",
                "Copy URL",
                "⌘C",
                ActionKind::CopyText,
                entry.url.clone(),
            )],
            control: None,
        });
    }
    items.sort_by(|left, right| {
        right
            .score
            .cmp(&left.score)
            .then_with(|| left.title.cmp(&right.title))
    });
    let cap = if limit == 0 {
        DEFAULT_RESULT_LIMIT
    } else {
        usize::try_from(limit)
            .unwrap_or(DEFAULT_RESULT_LIMIT)
            .min(MAX_RESULT_LIMIT)
    };
    items.truncate(cap);
    items
}

pub(crate) fn blended(match_score: i64, last_visit_unix_us: i64, visit_count: i64) -> i64 {
    let recency_secs = last_visit_unix_us.saturating_div(1_000_000).max(0);
    let visits = visit_count.clamp(0, 999);
    match_score
        .saturating_mul(10_000_000_000_000)
        .saturating_add(recency_secs.saturating_mul(1_000))
        .saturating_add(visits)
}

pub(crate) fn chrome_to_unix_us(raw: &str) -> i64 {
    const OFFSET_US: i64 = 11_644_473_600_000_000;
    raw.parse::<i64>()
        .unwrap_or(0)
        .saturating_sub(OFFSET_US)
        .max(0)
}

pub(crate) fn safari_to_unix_us(raw: &str) -> i64 {
    const OFFSET_SECS: f64 = 978_307_200.0;
    let cf = raw.parse::<f64>().unwrap_or(0.0);
    if !cf.is_finite() {
        return 0;
    }
    let unix_secs = cf + OFFSET_SECS;
    if unix_secs <= 0.0 {
        return 0;
    }
    let micros = unix_secs * 1_000_000.0;
    if micros >= i64::MAX as f64 {
        i64::MAX
    } else {
        micros as i64
    }
}

pub(crate) fn cap(mut entries: Vec<Entry>) -> Vec<Entry> {
    let mut index = HashMap::<String, usize>::new();
    let mut merged = Vec::new();
    for mut entry in entries.drain(..) {
        let Some(canon) = canonical_url(&entry.url) else {
            continue;
        };
        entry.title = sanitize_title(&entry.title);
        if let Some(slot) = index.get(&canon).copied() {
            merge(&mut merged[slot], entry);
        } else {
            index.insert(canon, merged.len());
            merged.push(entry);
        }
    }
    merged.sort_by(|left, right| {
        right
            .last_visit_unix_us
            .cmp(&left.last_visit_unix_us)
            .then_with(|| right.visit_count.cmp(&left.visit_count))
            .then_with(|| left.url.cmp(&right.url))
    });
    merged.truncate(MAX_MERGED_ENTRIES);
    merged
}

fn merge(existing: &mut Entry, entry: Entry) {
    let next_human = !entry.title.trim().is_empty() && !is_http_url(&entry.title);
    let existing_empty_or_url = existing.title.trim().is_empty() || is_http_url(&existing.title);
    if entry.last_visit_unix_us >= existing.last_visit_unix_us {
        existing.last_visit_unix_us = entry.last_visit_unix_us;
        existing.browser = entry.browser;
        existing.profile = entry.profile;
        if next_human || (existing.title.trim().is_empty() && !entry.title.trim().is_empty()) {
            existing.title = entry.title;
        }
    } else if existing_empty_or_url && next_human {
        existing.title = entry.title;
    }
    existing.visit_count = existing.visit_count.saturating_add(entry.visit_count);
}

struct TermQuery {
    lower: String,
    scorer: Scorer,
}

struct MultiTermScorer {
    phrase_lower: String,
    terms: Vec<TermQuery>,
    fields_lower: Vec<String>,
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
            fields_lower: Vec::with_capacity(5),
        }
    }

    fn score_fields(&mut self, fields: &[(&str, i64)]) -> Option<i64> {
        if self.terms.is_empty() {
            return Some(1);
        }
        // Lowercase each field once per entry into reusable buffers to avoid
        // O(terms * fields) heap allocations on every keystroke.
        self.fields_lower.resize_with(fields.len(), String::new);
        for (buf, &(field, _)) in self.fields_lower.iter_mut().zip(fields.iter()) {
            buf.clear();
            let trimmed = field.trim();
            if !trimmed.is_empty() {
                push_lowercase(buf, trimmed);
            }
        }
        let mut total = 0_i64;
        for term in &mut self.terms {
            let mut best = 0_i64;
            for (&(field, weight), lower) in fields.iter().zip(self.fields_lower.iter()) {
                if lower.is_empty() {
                    continue;
                }
                let raw = score_single_term(term, field.trim(), lower);
                if raw > 0 {
                    best = best.max(raw * weight);
                }
            }
            if best == 0 {
                return None;
            }
            total = total.saturating_add(best);
        }
        if self.terms.len() > 1
            && let Some(title_lower) = self.fields_lower.first()
            && title_lower.contains(&self.phrase_lower)
        {
            total = total.saturating_add(1_500);
        }
        Some(total)
    }
}

fn push_lowercase(out: &mut String, text: &str) {
    if text.is_ascii() {
        out.push_str(text);
        out.make_ascii_lowercase();
    } else {
        out.extend(text.chars().flat_map(char::to_lowercase));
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
