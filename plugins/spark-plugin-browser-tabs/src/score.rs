//! URL scheme validation, canonical URL normalization, and multi-term boundary-aware scoring.

use spark_plugin_guest::Scorer;

const MAX_TERMS: usize = 8;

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
        Some(idx) => (
            after_scheme.get(..idx)?,
            after_scheme.get(idx..).unwrap_or(""),
        ),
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

struct TermQuery {
    lower: String,
    scorer: Scorer,
}

pub(crate) struct MultiTermScorer {
    phrase_lower: String,
    terms: Vec<TermQuery>,
    fields_lower: Vec<String>,
}

impl MultiTermScorer {
    pub(crate) fn new(query: &str) -> Self {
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
            fields_lower: Vec::with_capacity(4),
        }
    }

    pub(crate) fn score_fields(&mut self, fields: &[(&str, i64)]) -> Option<i64> {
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
        for ch in text.chars() {
            out.extend(ch.to_lowercase());
        }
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
