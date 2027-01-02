//! Boundary-aware fuzzy scoring across app name + window title and UTF-8 safe truncation.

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

/// Scores `query` across `app_name` and `title` with word/CamelCase/CJK boundary awareness.
///
/// Every whitespace-delimited token must match either `title`, `app_name`, or the combined
/// string so multi-term queries like `"code main"` or `"safari rocket"` pinpoint the window.
pub(crate) fn score_window(query: &str, app_name: &str, title: &str) -> Option<i64> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return Some(0);
    }
    let tokens: Vec<&str> = trimmed.split_whitespace().collect();
    if tokens.is_empty() {
        return Some(0);
    }

    let mut total = 0_i64;
    let mut matched_app = false;
    let mut matched_title = false;
    let mut combined: Option<String> = None;

    for token in &tokens {
        let title_score = score_token_in_field(token, title);
        let app_score = score_token_in_field(token, app_name);
        match (title_score, app_score) {
            (Some(ts), Some(as_)) => {
                matched_title = true;
                matched_app = true;
                total += ts.max(as_) + 120;
            }
            (Some(ts), None) => {
                matched_title = true;
                total += ts;
            }
            (None, Some(as_)) => {
                matched_app = true;
                total += as_;
            }
            (None, None) => {
                let merged = combined.get_or_insert_with(|| format!("{app_name} {title}"));
                let fallback = fuzzy_score(token, &[merged.as_str()])?;
                total += fallback;
            }
        }
    }

    if tokens.len() > 1 && matched_app && matched_title {
        total += 450;
    }
    if let Some(whole_title) = score_token_in_field(trimmed, title) {
        total = total.max(whole_title + 250);
    }
    Some(total)
}

fn score_token_in_field(token: &str, field: &str) -> Option<i64> {
    let field_trimmed = field.trim();
    if field_trimmed.is_empty() || token.is_empty() {
        return None;
    }

    let needle: Vec<char> = token.chars().flat_map(char::to_lowercase).collect();
    let raw_chars: Vec<char> = field_trimmed.chars().collect();
    let hay: Vec<char> = raw_chars
        .iter()
        .map(|&ch| ch.to_lowercase().next().unwrap_or(ch))
        .collect();
    let boundaries = compute_boundaries(&raw_chars);

    if hay == needle {
        return Some(4_000);
    }
    if hay.starts_with(&needle) {
        return Some(3_100 - (hay.len().saturating_sub(needle.len()).min(200) as i64));
    }

    // Best contiguous occurrence: boundary prefix strongly beats mid-word substring.
    if needle.len() <= hay.len() {
        let mut best_contig: Option<i64> = None;
        for start in 0..=hay.len() - needle.len() {
            if hay[start..start + needle.len()] == needle[..] {
                let pos_penalty = (start.min(120)) as i64;
                let base = if boundaries[start] {
                    2_400 - pos_penalty * 2
                } else {
                    950 - pos_penalty
                };
                best_contig = Some(best_contig.map_or(base, |cur| cur.max(base)));
            }
        }
        if let Some(score) = best_contig {
            return Some(score);
        }
    }

    // Boundary initialism / acronym match (e.g. "rn" -> "Rocket Notes", "vsc" -> "Visual Studio Code").
    if let Some(acronym) = score_boundary_initials(&needle, &hay, &boundaries) {
        return Some(acronym);
    }

    // Boundary-aware ordered subsequence + nucleo fuzzy score.
    let subseq = score_subsequence(&needle, &hay, &boundaries);
    let nucleo = fuzzy_score(token, &[field_trimmed]);
    match (subseq, nucleo) {
        (Some(a), Some(b)) => Some(a.max(b)),
        (Some(a), None) => Some(a),
        (None, Some(b)) => Some(b),
        (None, None) => None,
    }
}

fn compute_boundaries(chars: &[char]) -> Vec<bool> {
    let mut out = Vec::with_capacity(chars.len());
    for (idx, &ch) in chars.iter().enumerate() {
        if idx == 0 {
            out.push(true);
            continue;
        }
        let prev = chars[idx - 1];
        let sep_boundary = is_separator(prev) && !is_separator(ch);
        let camel_boundary = prev.is_lowercase() && ch.is_uppercase();
        let digit_boundary = !prev.is_ascii_digit() && ch.is_ascii_digit();
        let cjk_boundary = is_cjk(ch) || is_cjk(prev);
        out.push(sep_boundary || camel_boundary || digit_boundary || cjk_boundary);
    }
    out
}

fn is_separator(ch: char) -> bool {
    ch.is_whitespace()
        || matches!(
            ch,
            '-' | '_' | '/' | '\\' | '.' | ':' | '·' | '—' | '–' | '(' | ')' | '[' | ']' | '|'
        )
}

fn is_cjk(ch: char) -> bool {
    matches!(
        ch as u32,
        0x3040..=0x30FF | 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xAC00..=0xD7AF | 0xF900..=0xFAFF
    )
}

fn score_boundary_initials(needle: &[char], hay: &[char], boundaries: &[bool]) -> Option<i64> {
    if needle.len() < 2 {
        return None;
    }
    let initials: Vec<char> = hay
        .iter()
        .enumerate()
        .filter_map(|(i, &ch)| (boundaries[i] && !is_separator(ch)).then_some(ch))
        .collect();
    if initials.starts_with(needle) {
        return Some(2_100 - (initials.len().saturating_sub(needle.len()).min(50) as i64) * 5);
    }
    None
}

fn score_subsequence(needle: &[char], hay: &[char], boundaries: &[bool]) -> Option<i64> {
    let mut n_idx = 0;
    let mut first_pos = 0;
    let mut prev_pos = 0;
    let mut score = 400_i64;

    for (h_idx, &h_ch) in hay.iter().enumerate() {
        if h_ch != needle[n_idx] {
            continue;
        }
        if n_idx == 0 {
            first_pos = h_idx;
        } else if h_idx == prev_pos + 1 {
            score += 95;
        } else {
            let gap = (h_idx - prev_pos - 1) as i64;
            score -= gap.min(25) * 4;
        }
        if boundaries[h_idx] {
            score += 140;
        }
        prev_pos = h_idx;
        n_idx += 1;
        if n_idx == needle.len() {
            let span = (prev_pos - first_pos + 1) as i64;
            if span > (needle.len() as i64) * 6 + 8 {
                return None;
            }
            return Some(score.max(80));
        }
    }
    None
}
