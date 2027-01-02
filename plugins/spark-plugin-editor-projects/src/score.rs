//! Fuzzy subsequence, word-boundary/acronym, and workspace recency scoring.

use crate::parse::Project;

pub fn compute_recency_boosts(projects: &[Project]) -> Vec<i64> {
    let mut positive_mtimes: Vec<u64> = projects
        .iter()
        .map(|p| p.mtime_ms)
        .filter(|ms| *ms > 0)
        .collect();
    positive_mtimes.sort_unstable_by(|a, b| b.cmp(a));
    positive_mtimes.dedup();

    projects
        .iter()
        .map(|proj| {
            let order_boost = 100usize.saturating_sub(proj.recent_rank.saturating_mul(8)) as i64;
            let mtime_boost = if proj.mtime_ms == 0 {
                0
            } else {
                let rank = positive_mtimes
                    .iter()
                    .position(|ms| *ms == proj.mtime_ms)
                    .unwrap_or(positive_mtimes.len());
                160i64
                    .saturating_sub((rank as i64).saturating_mul(14))
                    .max(20)
            };
            order_boost + mtime_boost
        })
        .collect()
}

pub fn score_workspace(
    query: &str,
    title: &str,
    path: &str,
    editor_badge: &str,
    recency_boost: i64,
) -> Option<i64> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return Some(300 + recency_boost);
    }
    let title_words = split_words(title);
    let title_acronym: String = title_words
        .iter()
        .filter_map(|w| w.chars().next())
        .collect();
    let title_lower = title.to_ascii_lowercase();
    let path_norm = path.replace('\\', "/");
    let path_lower = path_norm.to_ascii_lowercase();
    let tail_context = path_tail(&path_norm, 2);
    let tail_lower = tail_context.to_ascii_lowercase();
    let badge_lower = editor_badge.to_ascii_lowercase();

    let mut total = 0i64;
    for raw_tok in trimmed.split_whitespace() {
        let tok = raw_tok.to_ascii_lowercase();
        if tok.is_empty() {
            continue;
        }
        let title_hit =
            score_token_on_name(&tok, title, &title_lower, &title_words, &title_acronym);
        let tail_hit = score_path_tail(&tok, &tail_context, &tail_lower);
        let full_path_hit = if path_lower.contains(&tok) { 260 } else { 0 };
        let editor_hit = if badge_lower == tok || badge_lower.starts_with(&tok) {
            340
        } else {
            0
        };
        let best = title_hit.max(tail_hit).max(full_path_hit).max(editor_hit);
        if best == 0 {
            return None;
        }
        total += best;
    }
    Some(total + recency_boost)
}

fn score_token_on_name(
    tok: &str,
    raw_name: &str,
    lower_name: &str,
    words: &[String],
    acronym: &str,
) -> i64 {
    if lower_name == tok {
        return 1_500;
    }
    let mut best = 0i64;
    if lower_name.starts_with(tok) {
        let tightness = 60i64.saturating_sub(lower_name.len().saturating_sub(tok.len()) as i64 * 2);
        best = best.max(1_180 + tightness.max(0));
    }
    if !acronym.is_empty() {
        if acronym == tok {
            best = best.max(1_120);
        } else if acronym.starts_with(tok) {
            best = best.max(1_040);
        }
    }
    if let Some(wb_score) = word_prefix_chain_score(tok, words) {
        best = best.max(wb_score);
    }
    if words.iter().skip(1).any(|w| w.starts_with(tok)) {
        best = best.max(920);
    }
    if let Some(pos) = lower_name.find(tok) {
        let pos_penalty = (pos as i64 * 4).min(80);
        best = best.max(760 - pos_penalty);
    }
    if let Some(fuzzy) = fuzzy_subsequence_score(raw_name, tok) {
        best = best.max(fuzzy);
    }
    best
}

/// Scores multi-word prefix abbreviations such as `sp` -> `spark-plugin`,
/// `duf` -> `draki-updater-fixture`, or `edpr` -> `editor-projects`.
fn word_prefix_chain_score(tok: &str, words: &[String]) -> Option<i64> {
    let q: Vec<char> = tok.chars().collect();
    if q.len() < 2 || words.len() < 2 {
        return None;
    }
    let word_chars: Vec<Vec<char>> = words.iter().map(|w| w.chars().collect()).collect();
    let n = q.len();
    // dp[i] = max words matched to consume q[0..i]
    let mut dp = vec![-1i64; n + 1];
    dp[0] = 0;
    for (w_idx, wc) in word_chars.iter().enumerate() {
        let mut next = dp.clone();
        for consumed in 0..n {
            if dp[consumed] < 0 {
                continue;
            }
            let max_take = wc.len().min(n - consumed);
            for take in 1..=max_take {
                if q[consumed..consumed + take] != wc[..take] {
                    break;
                }
                let anchor_bonus = if w_idx == 0 && consumed == 0 { 45 } else { 0 };
                let candidate = dp[consumed] + 30 + (take as i64 * 12) + anchor_bonus;
                if candidate > next[consumed + take] {
                    next[consumed + take] = candidate;
                }
            }
        }
        dp = next;
    }
    if dp[n] > 0 {
        Some(980 + dp[n].min(130))
    } else {
        None
    }
}

/// Boundary-aware DP subsequence scorer over `haystack` for `needle` (lowercase ASCII/Unicode).
pub fn fuzzy_subsequence_score(haystack: &str, needle: &str) -> Option<i64> {
    let q: Vec<char> = needle.chars().flat_map(char::to_lowercase).collect();
    let raw_chars: Vec<char> = haystack.chars().collect();
    if q.is_empty() || q.len() > raw_chars.len() {
        return None;
    }
    let hay_lower: Vec<char> = raw_chars
        .iter()
        .map(|c| c.to_lowercase().next().unwrap_or(*c))
        .collect();
    let boundaries = char_boundaries(&raw_chars);
    let m = q.len();
    let n = hay_lower.len();
    let neg_inf = i64::MIN / 4;
    let mut prev_row = vec![neg_inf; n];
    let mut curr_row = vec![neg_inf; n];

    for j in 0..n {
        if hay_lower[j] == q[0] {
            let b_bonus = if boundaries[j] { 80 } else { 0 };
            let lead_penalty = (j as i64 * 4).min(60);
            prev_row[j] = 460 + b_bonus - lead_penalty;
        }
    }

    for (qi, &q_ch) in q.iter().enumerate().take(m).skip(1) {
        curr_row.fill(neg_inf);
        for j in qi..n {
            if hay_lower[j] != q_ch {
                continue;
            }
            let b_bonus = if boundaries[j] { 70 } else { 0 };
            let mut best_prev = neg_inf;
            for (prev_j, &prev_score) in prev_row.iter().enumerate().take(j).skip(qi - 1) {
                if prev_score <= neg_inf / 2 {
                    continue;
                }
                let gap = (j - prev_j - 1) as i64;
                let step = if gap == 0 {
                    48 + b_bonus
                } else {
                    b_bonus - (gap * 5).min(75)
                };
                let cand = prev_score + step;
                if cand > best_prev {
                    best_prev = cand;
                }
            }
            curr_row[j] = best_prev;
        }
        std::mem::swap(&mut prev_row, &mut curr_row);
    }

    let best = prev_row.into_iter().max().unwrap_or(neg_inf);
    if best <= neg_inf / 2 {
        None
    } else {
        Some(best.max(320))
    }
}

fn char_boundaries(chars: &[char]) -> Vec<bool> {
    let mut out = vec![false; chars.len()];
    for idx in 0..chars.len() {
        if idx == 0 {
            out[idx] = true;
            continue;
        }
        let prev = chars[idx - 1];
        let curr = chars[idx];
        let sep_boundary = !prev.is_alphanumeric() && curr.is_alphanumeric();
        let camel_boundary = prev.is_lowercase() && curr.is_uppercase();
        let digit_boundary = prev.is_alphabetic() && curr.is_ascii_digit();
        out[idx] = sep_boundary || camel_boundary || digit_boundary;
    }
    out
}

pub fn split_words(text: &str) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    let boundaries = char_boundaries(&chars);
    let mut words = Vec::new();
    let mut current = String::new();
    for (idx, &ch) in chars.iter().enumerate() {
        if !ch.is_alphanumeric() {
            if !current.is_empty() {
                words.push(std::mem::take(&mut current));
            }
            continue;
        }
        if boundaries[idx] && !current.is_empty() {
            words.push(std::mem::take(&mut current));
        }
        for lower in ch.to_lowercase() {
            current.push(lower);
        }
    }
    if !current.is_empty() {
        words.push(current);
    }
    words
}

fn path_tail(norm_path: &str, segments: usize) -> String {
    let parts: Vec<&str> = norm_path
        .trim_end_matches('/')
        .split('/')
        .filter(|p| !p.is_empty())
        .collect();
    let start = parts.len().saturating_sub(segments);
    parts[start..].join("/")
}

fn score_path_tail(tok: &str, tail: &str, lower: &str) -> i64 {
    if tail.is_empty() {
        return 0;
    }
    if lower.contains(tok) {
        return 560;
    }
    fuzzy_subsequence_score(tail, tok)
        .map(|s| (s * 6) / 10)
        .unwrap_or(0)
}
