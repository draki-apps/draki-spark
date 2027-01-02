//! Sub-millisecond inline ghost-text autosuggestion engine (`zsh-autosuggestions` semantics).

use super::store::{QueryHistoryEntry, QueryHistoryStore, now_unix_ms};

const HALF_LIFE_MS: f64 = 14.0 * 86_400_000.0;

/// Best inline ghost-text completion match for the current launcher input.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AutosuggestMatch {
    /// Complete suggested query preserving the user's exact typed prefix casing.
    pub full_query: String,
    /// Trailing completion suffix rendered in muted ghost ink after the cursor.
    pub ghost_suffix: String,
    /// Backing row id in [`QueryHistoryStore`].
    pub entry_id: i64,
    /// Recorded execution count for this history entry.
    pub use_count: u32,
    /// Last execution timestamp in Unix milliseconds.
    pub last_used_ms: i64,
}

impl AutosuggestMatch {
    /// Accepts the entire suggestion (`Ctrl+E`).
    pub fn accept_full(&self, current_input: &str) -> String {
        AutosuggestEngine::accept_full(current_input, &self.full_query)
    }

    /// Accepts one logical word/segment of the ghost suffix (`Alt+ArrowRight` / `Alt+F`).
    pub fn accept_next_word(&self, current_input: &str) -> String {
        AutosuggestEngine::accept_next_word(current_input, &self.full_query)
    }
}

/// Stateless prefix-matching autosuggest ranker over a [`QueryHistoryStore`].
#[derive(Debug, Default, Clone, Copy)]
pub struct AutosuggestEngine;

impl AutosuggestEngine {
    /// Finds the best inline ghost suggestion for `prefix` at the current wall-clock time.
    pub fn suggest(prefix: &str, store: &QueryHistoryStore) -> Option<AutosuggestMatch> {
        Self::suggest_at(prefix, store, now_unix_ms())
    }

    /// Deterministic variant of [`Self::suggest`] evaluated at `now_ms`.
    ///
    /// Preserves the user's exact typed prefix casing and slices `ghost_suffix` strictly
    /// on UTF-8 char boundaries so CJK, emoji, and mixed-case inputs never panic.
    pub fn suggest_at(
        prefix: &str,
        store: &QueryHistoryStore,
        now_ms: i64,
    ) -> Option<AutosuggestMatch> {
        if prefix.is_empty() || prefix.trim().is_empty() {
            return None;
        }
        let entries = store.snapshot_arc();
        Self::suggest_in_entries(prefix, &entries, now_ms)
    }

    /// Evaluates the best prefix suggestion against a pre-fetched MRU slice.
    pub fn suggest_in_entries(
        prefix: &str,
        entries: &[QueryHistoryEntry],
        now_ms: i64,
    ) -> Option<AutosuggestMatch> {
        if prefix.is_empty() || prefix.trim().is_empty() {
            return None;
        }
        let mut best: Option<(&QueryHistoryEntry, &str, f64)> = None;
        for entry in entries {
            let Some(ghost_suffix) = strip_prefix_case_insensitive(&entry.query, prefix) else {
                continue;
            };
            if ghost_suffix.is_empty() {
                continue;
            }
            let score = rank_entry(entry, now_ms);
            let better = match &best {
                None => true,
                Some((prev, _, prev_score)) => {
                    score > *prev_score
                        || ((score - *prev_score).abs() <= f64::EPSILON
                            && (entry.last_used_ms > prev.last_used_ms
                                || (entry.last_used_ms == prev.last_used_ms && entry.id > prev.id)))
                }
            };
            if better {
                best = Some((entry, ghost_suffix, score));
            }
        }
        best.map(|(entry, ghost_suffix, _)| {
            let mut full_query = String::with_capacity(prefix.len() + ghost_suffix.len());
            full_query.push_str(prefix);
            full_query.push_str(ghost_suffix);
            AutosuggestMatch {
                full_query,
                ghost_suffix: ghost_suffix.to_owned(),
                entry_id: entry.id,
                use_count: entry.use_count,
                last_used_ms: entry.last_used_ms,
            }
        })
    }

    /// Returns the accepted full query string for `Ctrl+E`.
    pub fn accept_full(current_input: &str, full_query: &str) -> String {
        if let Some(suffix) = strip_prefix_case_insensitive(full_query, current_input) {
            let mut out = String::with_capacity(current_input.len() + suffix.len());
            out.push_str(current_input);
            out.push_str(suffix);
            out
        } else {
            full_query.to_string()
        }
    }

    /// Advances `current_input` by the next word/delimiter chunk of `full_query`.
    ///
    /// Designed for `Alt+ArrowRight` / `Alt+F`: consumes leading whitespace plus the
    /// next contiguous word run (or single CJK/punctuation char chunk) without ever
    /// splitting a UTF-8 codepoint.
    pub fn accept_next_word(current_input: &str, full_query: &str) -> String {
        let Some(suffix) = strip_prefix_case_insensitive(full_query, current_input) else {
            return current_input.to_string();
        };
        if suffix.is_empty() {
            return current_input.to_string();
        }
        let mut iter = suffix.char_indices().peekable();
        let mut end = suffix.len();
        let mut saw_non_ws = false;
        let mut first_is_cjk = false;

        while let Some((idx, ch)) = iter.next() {
            if !saw_non_ws {
                if ch.is_whitespace() {
                    continue;
                }
                saw_non_ws = true;
                first_is_cjk = is_cjk(ch);
                if first_is_cjk {
                    end = idx + ch.len_utf8();
                    // Group consecutive CJK characters up to the next space/punctuation/ASCII run.
                    while let Some(&(next_idx, next_ch)) = iter.peek() {
                        if is_cjk(next_ch) {
                            end = next_idx + next_ch.len_utf8();
                            iter.next();
                        } else {
                            break;
                        }
                    }
                    break;
                }
                continue;
            }
            if ch.is_whitespace() || (is_word_separator(ch) && !first_is_cjk) || is_cjk(ch) {
                end = idx;
                break;
            }
        }
        let take = &suffix[..end];
        let mut out = String::with_capacity(current_input.len() + take.len());
        out.push_str(current_input);
        out.push_str(take);
        out
    }
}

/// Strips `prefix` from `candidate` case-insensitively on exact UTF-8 char boundaries.
///
/// Works safely even when lowercasing expands or contracts byte length (e.g. Unicode
/// case-folding) and never panics on CJK or multi-codepoint emoji.
pub(crate) fn strip_prefix_case_insensitive<'a>(
    candidate: &'a str,
    prefix: &str,
) -> Option<&'a str> {
    let mut cand_chars = candidate.char_indices();
    for p_ch in prefix.chars() {
        let (_, c_ch) = cand_chars.next()?;
        if !chars_eq_ignore_case(c_ch, p_ch) {
            return None;
        }
    }
    let split_at = cand_chars
        .next()
        .map(|(idx, _)| idx)
        .unwrap_or(candidate.len());
    candidate.get(split_at..)
}

fn chars_eq_ignore_case(a: char, b: char) -> bool {
    if a == b {
        return true;
    }
    if a.is_ascii() && b.is_ascii() {
        return a.eq_ignore_ascii_case(&b);
    }
    a.to_lowercase().eq(b.to_lowercase())
}

fn rank_entry(entry: &QueryHistoryEntry, now_ms: i64) -> f64 {
    let elapsed_ms = (now_ms.saturating_sub(entry.last_used_ms)).max(0) as f64;
    let recency = 0.5_f64.powf(elapsed_ms / HALF_LIFE_MS);
    let freq_boost = 1.0 + (f64::from(entry.use_count.max(1))).ln();
    recency * freq_boost
}

fn is_word_separator(ch: char) -> bool {
    matches!(ch, '/' | '\\' | '-' | '_' | '.' | ':' | '?' | '&' | '=')
}

fn is_cjk(ch: char) -> bool {
    matches!(
        ch as u32,
        0x4E00..=0x9FFF
            | 0x3400..=0x4DBF
            | 0x3040..=0x30FF
            | 0xAC00..=0xD7AF
    )
}
