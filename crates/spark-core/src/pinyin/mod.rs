//! Toneless Mandarin readings for filename search.
//!
//! The embedded table is generated from the MIT-licensed
//! [pinyin-data](https://github.com/mozillazg/pinyin-data) `pinyin.txt`
//! (version 0.16.2). Characters in `U+4E00..=U+9FFF` keep a primary syllable
//! and at most one alternate. Further readings are omitted. A few common
//! polyphonic characters (`重` `长` `行` `和` `参`) use a fixed pair so the
//! second dictionary reading cannot crowd out the pronunciation people type.

mod table;

use table::{has_reading, reading_of};

const STACK_QUERY_CAP: usize = 128;

/// How strictly a pinyin query may anchor inside a filename.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MatchMode {
    /// One directory listing. Single letters are allowed and may start at any Han run.
    Browse,
    /// Home-wide search. Queries shorter than two letters stay literal, and a two-letter
    /// pinyin query may anchor only on the first Han run.
    Search,
}

/// Rank band for one filename. The numeric gaps stay wider than `rank_items_smart`'s
/// usage boost (1_200), so a heavily used weaker hit cannot jump a band.
///
/// ASCII substring hits that are not a prefix sit below initials. Otherwise `f xm`
/// would fill the result list with Spotlight's `*xm*` matches and hide `项目`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum MatchClass {
    ExactPrefix,
    HanSubstring,
    FullPinyin,
    Initials,
    LiteralSubstring,
}

impl MatchClass {
    pub(crate) const fn base(self) -> i64 {
        match self {
            Self::ExactPrefix => 8_000,
            Self::HanSubstring => 6_000,
            Self::FullPinyin => 4_000,
            Self::Initials => 2_000,
            Self::LiteralSubstring => 700,
        }
    }
}

pub(crate) fn match_name(name: &str, query: &str, mode: MatchMode) -> Option<MatchClass> {
    let raw_query = query.trim();
    if raw_query.is_empty() || name.is_empty() {
        return None;
    }
    if raw_query.is_ascii() {
        let mut stack_buf = [0_u8; STACK_QUERY_CAP];
        let owned_buf: String;
        let q: &str = if !raw_query.bytes().any(|byte| byte.is_ascii_uppercase()) {
            raw_query
        } else if raw_query.len() <= STACK_QUERY_CAP {
            for (dst, src) in stack_buf[..raw_query.len()]
                .iter_mut()
                .zip(raw_query.bytes())
            {
                *dst = src.to_ascii_lowercase();
            }
            // SAFETY-FREE UTF-8 conversion: lowercased ASCII bytes remain valid UTF-8.
            std::str::from_utf8(&stack_buf[..raw_query.len()]).unwrap_or("")
        } else {
            owned_buf = raw_query.to_ascii_lowercase();
            &owned_buf
        };
        return match_ascii_query(name, q, mode);
    }

    // Non-ASCII query (CJK, emoji, accented Latin): fast-reject pure-ASCII names in O(1)
    // unless the query only contains Kelvin sign (`U+212A`, which lowercases to ASCII `'k'`).
    if name.is_ascii()
        && !raw_query
            .chars()
            .all(|ch| ch.is_ascii() || ch == '\u{212A}')
    {
        return None;
    }
    if lowercase_starts_with(name, raw_query) {
        return Some(MatchClass::ExactPrefix);
    }
    lowercase_contains(name, raw_query).then_some(MatchClass::HanSubstring)
}

#[inline]
fn match_ascii_query(name: &str, query_lower: &str, mode: MatchMode) -> Option<MatchClass> {
    let q_bytes = query_lower.as_bytes();
    // O(1) pure-ASCII fast-path: zero heap allocations and zero pinyin table touches.
    if name.is_ascii() {
        let n_bytes = name.as_bytes();
        if n_bytes.len() < q_bytes.len() {
            return None;
        }
        if n_bytes[..q_bytes.len()].eq_ignore_ascii_case(q_bytes) {
            return Some(MatchClass::ExactPrefix);
        }
        if mode == MatchMode::Search && contains_ascii_lower(n_bytes, q_bytes) {
            return Some(MatchClass::LiteralSubstring);
        }
        return None;
    }

    // Non-ASCII name (mixed CJK + ASCII, emojis, etc.) with ASCII query:
    if name.len() >= q_bytes.len()
        && name.is_char_boundary(q_bytes.len())
        && name.as_bytes()[..q_bytes.len()].is_ascii()
    {
        if name.as_bytes()[..q_bytes.len()].eq_ignore_ascii_case(q_bytes) {
            return Some(MatchClass::ExactPrefix);
        }
    } else if lowercase_starts_with(name, query_lower) {
        return Some(MatchClass::ExactPrefix);
    }

    let can_try_pinyin = (mode == MatchMode::Browse || q_bytes.len() >= 2)
        && q_bytes.iter().all(u8::is_ascii_lowercase);
    if can_try_pinyin {
        let stop_after_first = mode == MatchMode::Search && q_bytes.len() == 2;
        if anchor_byte_starts(name, stop_after_first)
            .any(|start| matches_full(name, start, query_lower))
        {
            return Some(MatchClass::FullPinyin);
        }
        if anchor_byte_starts(name, stop_after_first)
            .any(|start| matches_initials(name, start, q_bytes))
        {
            return Some(MatchClass::Initials);
        }
    }

    if mode == MatchMode::Search && lowercase_contains_ascii(name, q_bytes) {
        return Some(MatchClass::LiteralSubstring);
    }
    None
}

#[inline]
fn contains_ascii_lower(haystack: &[u8], needle_lower: &[u8]) -> bool {
    let n_len = needle_lower.len();
    if n_len == 0 {
        return true;
    }
    if haystack.len() < n_len {
        return false;
    }
    let first = needle_lower[0];
    let first_upper = first.to_ascii_uppercase();
    let last_start = haystack.len() - n_len;
    let mut i = 0;
    while i <= last_start {
        let b = haystack[i];
        if (b == first || b == first_upper)
            && haystack[i..i + n_len].eq_ignore_ascii_case(needle_lower)
        {
            return true;
        }
        i += 1;
    }
    false
}

#[inline]
fn lowercase_contains_ascii(haystack: &str, needle_lower: &[u8]) -> bool {
    // UTF-8 multi-byte sequences only use bytes >= 0x80, so pure ASCII byte matching works
    // directly on UTF-8 bytes; only check Kelvin sign fallback if U+212A (E2 84 AA) is present.
    if contains_ascii_lower(haystack.as_bytes(), needle_lower) {
        return true;
    }
    haystack.contains('\u{212A}')
        && std::str::from_utf8(needle_lower)
            .ok()
            .is_some_and(|needle| lowercase_contains(haystack, needle))
}

fn lowercase_starts_with(haystack: &str, needle: &str) -> bool {
    iter_starts_with(
        haystack.chars().flat_map(char::to_lowercase),
        needle.chars().flat_map(char::to_lowercase),
    )
}

fn lowercase_contains(haystack: &str, needle: &str) -> bool {
    let mut hay = haystack.chars().flat_map(char::to_lowercase);
    loop {
        if iter_starts_with(hay.clone(), needle.chars().flat_map(char::to_lowercase)) {
            return true;
        }
        if hay.next().is_none() {
            return false;
        }
    }
}

#[inline]
fn iter_starts_with(
    mut hay: impl Iterator<Item = char>,
    needle: impl Iterator<Item = char>,
) -> bool {
    for target in needle {
        if hay.next() != Some(target) {
            return false;
        }
    }
    true
}

fn anchor_byte_starts(name: &str, stop_after_first: bool) -> impl Iterator<Item = usize> + '_ {
    let mut previous_han = false;
    let mut stopped = false;
    name.char_indices().filter_map(move |(byte_idx, ch)| {
        if stopped {
            return None;
        }
        let han = has_reading(ch);
        let is_start = han && !previous_han;
        previous_han = han;
        if is_start {
            if stop_after_first {
                stopped = true;
            }
            Some(byte_idx)
        } else {
            None
        }
    })
}

fn matches_full(name: &str, start_byte: usize, query: &str) -> bool {
    fn rec(tail: &str, query: &str, qi: usize) -> bool {
        if qi >= query.len() {
            return true;
        }
        let Some(ch) = tail.chars().next() else {
            return false;
        };
        let next = &tail[ch.len_utf8()..];
        if let Some(reading) = reading_of(ch) {
            return step(next, query, qi, reading.primary)
                || reading
                    .alternate
                    .is_some_and(|alternate| step(next, query, qi, alternate));
        }
        if ch.is_ascii_alphabetic() {
            return query.as_bytes()[qi] == (ch as u8).to_ascii_lowercase()
                && rec(next, query, qi + 1);
        }
        rec(next, query, qi)
    }

    fn step(next: &str, query: &str, qi: usize, syllable: &str) -> bool {
        let rest = &query[qi..];
        if rest.starts_with(syllable) {
            rec(next, query, qi + syllable.len())
        } else {
            syllable.starts_with(rest)
        }
    }

    name.get(start_byte..)
        .is_some_and(|tail| rec(tail, query, 0))
}

fn matches_initials(name: &str, start_byte: usize, query: &[u8]) -> bool {
    fn rec(tail: &str, query: &[u8], qi: usize) -> bool {
        if qi >= query.len() {
            return true;
        }
        let Some(ch) = tail.chars().next() else {
            return false;
        };
        let next = &tail[ch.len_utf8()..];
        if let Some(reading) = reading_of(ch) {
            let wanted = query[qi];
            let primary = reading.primary.as_bytes()[0];
            if primary == wanted && rec(next, query, qi + 1) {
                return true;
            }
            if let Some(alternate) = reading.alternate {
                let initial = alternate.as_bytes()[0];
                if initial != primary && initial == wanted && rec(next, query, qi + 1) {
                    return true;
                }
            }
            return false;
        }
        rec(next, query, qi)
    }

    name.get(start_byte..)
        .is_some_and(|tail| rec(tail, query, 0))
}

#[cfg(test)]
mod tests;
