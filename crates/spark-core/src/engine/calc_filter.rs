//! Zero-allocation calculator pre-filtering and bounded LRU memoization for Tier-1 hot paths.
//!
//! Numbat VM evaluation clones a full prelude-loaded interpreter context (~2.7 MiB). Skipping
//! multi-word plain-text queries (`"rg fn"`, `"lock screen"`) and dangling trailing binary
//! operators (`"128*"`, `"128*42+"`), while memoizing the 16 most recent pure expressions,
//! eliminates wasted multi-megabyte VM clones on sequential keystrokes.

use std::collections::VecDeque;

use super::has_explicit_calc_prefix;
use crate::model::SearchItem;

const MAX_CALC_EXPR_BYTES: usize = 1024;
const MAX_MEMO_EXPR_BYTES: usize = 256;
const CALC_MEMO_CAPACITY: usize = 16;

#[derive(Default)]
pub(super) struct CalcMemoCache {
    entries: VecDeque<(String, Option<SearchItem>)>,
}

impl CalcMemoCache {
    pub(super) fn get(&mut self, expr: &str) -> Option<Option<SearchItem>> {
        let pos = self.entries.iter().rposition(|(k, _)| k == expr)?;
        if pos + 1 < self.entries.len()
            && let Some(promoted) = self.entries.remove(pos)
        {
            self.entries.push_back(promoted);
        }
        self.entries.back().map(|(_, v)| v.clone())
    }

    pub(super) fn insert(&mut self, expr: String, item: Option<SearchItem>) {
        self.entries.retain(|(k, _)| k != &expr);
        while self.entries.len() >= CALC_MEMO_CAPACITY {
            self.entries.pop_front();
        }
        self.entries.push_back((expr, item));
    }
}

#[inline]
pub(super) fn is_memo_cacheable(trimmed: &str) -> bool {
    !trimmed.is_empty()
        && trimmed.len() <= MAX_MEMO_EXPR_BYTES
        && !contains_ignore_ascii_case(trimmed, "now")
}

/// Fast zero-allocation pre-check that returns `false` only when `raw` can never evaluate
/// to a Numbat calculator value (oversized, dangling binary operator, plain single word,
/// or multi-word identifier text with no digits, math symbols, or unit conversion tokens).
pub(super) fn might_be_calc_expression(raw: &str) -> bool {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > MAX_CALC_EXPR_BYTES {
        return false;
    }
    let explicit = has_explicit_calc_prefix(trimmed);
    let body = trimmed
        .strip_prefix('=')
        .or_else(|| trimmed.strip_prefix('＝'))
        .map_or(trimmed, str::trim);
    if body.is_empty() || has_explicit_calc_prefix(body) {
        return false;
    }
    let Some(last) = body.chars().next_back() else {
        return false;
    };
    if is_dangling_trailing_operator(last) {
        return false;
    }
    if is_single_plain_word(body) {
        return false;
    }
    if explicit {
        return true;
    }
    let mut has_digit_or_math = false;
    for ch in body.chars() {
        if ch.is_ascii_digit() || ('\u{FF10}'..='\u{FF19}').contains(&ch) || is_math_symbol(ch) {
            has_digit_or_math = true;
            break;
        }
    }
    has_digit_or_math || has_unit_conversion_keyword(body)
}

#[inline]
fn is_dangling_trailing_operator(ch: char) -> bool {
    matches!(
        ch,
        '+' | '-'
            | '*'
            | '/'
            | '^'
            | '('
            | '['
            | '{'
            | '＋'
            | '－'
            | '−'
            | '–'
            | '×'
            | '✕'
            | '＊'
            | '⋅'
            | '÷'
            | '／'
            | '＾'
            | '（'
            | '［'
            | '【'
    )
}

#[inline]
fn is_math_symbol(ch: char) -> bool {
    matches!(
        ch,
        '+' | '-'
            | '*'
            | '/'
            | '^'
            | '%'
            | '!'
            | '('
            | ')'
            | '['
            | ']'
            | '='
            | '＋'
            | '－'
            | '−'
            | '–'
            | '×'
            | '✕'
            | '＊'
            | '⋅'
            | '÷'
            | '／'
            | '（'
            | '）'
            | '［'
            | '］'
            | '【'
            | '】'
            | '＾'
            | '％'
            | '＝'
            | '→'
    )
}

#[inline]
fn is_single_plain_word(s: &str) -> bool {
    let mut chars = s.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    let is_word = |c: char| c.is_alphabetic() || c == '_' || c == '\'';
    is_word(first) && chars.all(is_word)
}

#[inline]
fn has_unit_conversion_keyword(s: &str) -> bool {
    contains_ignore_ascii_case(s, " to ")
        || contains_ignore_ascii_case(s, " in ")
        || contains_ignore_ascii_case(s, " as ")
        || s.contains("->")
}

#[inline]
fn contains_ignore_ascii_case(haystack: &str, needle: &str) -> bool {
    let hb = haystack.as_bytes();
    let nb = needle.as_bytes();
    hb.len() >= nb.len() && hb.windows(nb.len()).any(|w| w.eq_ignore_ascii_case(nb))
}
