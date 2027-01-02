//! Multi-term breadcrumb segment scoring for macOS menu bar commands.

use spark_plugin_guest::fuzzy_score;

pub(crate) fn truncate_utf8_chars(text: &str, max_chars: usize) -> String {
    if max_chars == 0 {
        return String::new();
    }
    let mut iter = text.char_indices();
    let Some((cut_byte, _)) = iter.nth(max_chars) else {
        return text.to_owned();
    };
    let keep = max_chars.saturating_sub(1);
    let end_byte = if keep == 0 {
        0
    } else {
        text.char_indices()
            .nth(keep)
            .map(|(idx, _)| idx)
            .unwrap_or(cut_byte)
    };
    let prefix = text.get(..end_byte).unwrap_or("").trim_end();
    format!("{prefix}…")
}

/// Splits user query into search terms across spaces and breadcrumb delimiters (`›`, `>`, `/`).
pub(crate) fn split_query_terms(query: &str) -> Vec<&str> {
    query
        .split(|ch: char| ch.is_whitespace() || matches!(ch, '\u{203A}' | '>' | '/'))
        .map(str::trim)
        .filter(|term| !term.is_empty())
        .collect()
}

/// Scores a menu command across its breadcrumb segments (`["Edit", "Find", "Find Next"]`).
///
/// Every query term must match at least one segment (or the app name / full breadcrumb).
/// Leaf command hits and ordered left-to-right breadcrumb progression receive strong bonuses.
pub(crate) fn score_menu_command(
    terms: &[&str],
    raw_query: &str,
    segments: &[String],
    breadcrumb: &str,
    app: &str,
) -> Option<i64> {
    if terms.is_empty() {
        return Some(1);
    }
    let leaf_idx = segments.len().saturating_sub(1);
    let mut total = 0_i64;
    let mut prev_seg_idx: Option<usize> = None;
    let mut ordered_chain = true;
    let mut leaf_matched = false;

    for term in terms {
        let needle: Vec<char> = term.chars().flat_map(char::to_lowercase).collect();
        let mut best_seg: Option<(usize, i64)> = None;
        for (idx, seg) in segments.iter().enumerate() {
            if let Some(mut seg_score) = score_segment(term, &needle, seg) {
                if idx == leaf_idx {
                    seg_score += 550;
                }
                if best_seg.is_none_or(|(_, cur)| seg_score > cur) {
                    best_seg = Some((idx, seg_score));
                }
            }
        }

        if let Some((matched_idx, seg_score)) = best_seg {
            if matched_idx == leaf_idx {
                leaf_matched = true;
            }
            if let Some(prev) = prev_seg_idx
                && matched_idx < prev
            {
                ordered_chain = false;
            }
            prev_seg_idx = Some(matched_idx);
            total += seg_score;
        } else {
            let fallback = fuzzy_score(term, &[breadcrumb, app])?;
            ordered_chain = false;
            total += fallback;
        }
    }

    if terms.len() > 1 && ordered_chain {
        total += 450;
    }
    if leaf_matched {
        total += 300;
    }
    if let Some(leaf) = segments.last() {
        let trimmed = raw_query.trim();
        let q_needle: Vec<char> = trimmed.chars().flat_map(char::to_lowercase).collect();
        if let Some(whole_leaf) = score_segment(trimmed, &q_needle, leaf) {
            total = total.max(whole_leaf + 900);
        }
    }
    // Prefer shallower menu paths when scores are otherwise close.
    total -= (segments.len().min(6) as i64) * 5;
    Some(total)
}

fn score_segment(term: &str, needle: &[char], segment: &str) -> Option<i64> {
    let seg = segment.trim().trim_end_matches(['…', '.']);
    let seg = if seg.is_empty() { segment.trim() } else { seg };
    if seg.is_empty() || needle.is_empty() {
        return None;
    }

    let raw_chars: Vec<char> = seg.chars().collect();
    let hay: Vec<char> = raw_chars
        .iter()
        .map(|&ch| ch.to_lowercase().next().unwrap_or(ch))
        .collect();
    let boundaries = word_boundaries(&raw_chars);

    if hay == needle {
        return Some(3_000);
    }
    if hay.starts_with(needle) {
        return Some(2_400 - (hay.len().saturating_sub(needle.len()).min(80) as i64) * 2);
    }
    if needle.len() <= hay.len() {
        let mut best: Option<i64> = None;
        for start in 0..=hay.len() - needle.len() {
            if hay[start..start + needle.len()] == needle[..] {
                let s = if boundaries[start] {
                    1_900 - (start.min(60) as i64) * 2
                } else {
                    850 - (start.min(60) as i64)
                };
                best = Some(best.map_or(s, |cur| cur.max(s)));
            }
        }
        if let Some(found) = best {
            return Some(found);
        }
    }

    // Acronym match on segment words (e.g. "nw" -> "New Window", "jsc" -> "JavaScript Console").
    if needle.len() >= 2 {
        let initials: Vec<char> = hay
            .iter()
            .enumerate()
            .filter_map(|(i, &c)| (boundaries[i] && !c.is_whitespace()).then_some(c))
            .collect();
        if initials.starts_with(needle) {
            return Some(1_750);
        }
    }

    fuzzy_score(term, &[seg])
}

fn word_boundaries(chars: &[char]) -> Vec<bool> {
    let mut out = Vec::with_capacity(chars.len());
    for (idx, &ch) in chars.iter().enumerate() {
        if idx == 0 {
            out.push(true);
            continue;
        }
        let prev = chars[idx - 1];
        let sep = prev.is_whitespace() || matches!(prev, '-' | '_' | '/' | ':' | '&');
        let camel = prev.is_lowercase() && ch.is_uppercase();
        let cjk = is_cjk(ch) || is_cjk(prev);
        out.push(sep || camel || cjk);
    }
    out
}

fn is_cjk(ch: char) -> bool {
    matches!(
        ch as u32,
        0x3040..=0x30FF | 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xAC00..=0xD7AF | 0xF900..=0xFAFF
    )
}
