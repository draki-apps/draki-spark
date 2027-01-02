//! Stateful Zsh-style `up-line-or-search` / `down-line-or-search` history navigator.

use super::autosuggest::strip_prefix_case_insensitive;
use super::store::{QueryHistoryEntry, QueryHistoryStore};

/// Tracks draft input, optional prefix filter, and cursor offset while cycling history.
///
/// Matches Zsh semantics:
/// - On the first `step_older`, saves `current_input` as the draft.
/// - If `current_input` is non-empty, cycles only through prefix-matching entries.
/// - If `current_input` is empty, cycles through the full MRU history list.
/// - Stepping newer past index `0` restores the exact saved draft and resets state.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct HistoryNavigator {
    draft_query: Option<String>,
    prefix_filter: Option<String>,
    cursor: Option<usize>,
}

impl HistoryNavigator {
    /// Creates an idle history navigator.
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns `true` when currently browsing a history slot.
    pub fn is_active(&self) -> bool {
        self.cursor.is_some()
    }

    /// Returns the saved pre-cycling draft query, if active.
    pub fn draft_query(&self) -> Option<&str> {
        self.draft_query.as_deref()
    }

    /// Returns the current 0-based cursor within the filtered MRU match list.
    pub fn cursor(&self) -> Option<usize> {
        self.cursor
    }

    /// Returns the active prefix filter, if any.
    pub fn prefix_filter(&self) -> Option<&str> {
        self.prefix_filter.as_deref()
    }

    /// Steps one entry older in history, returning the query string to place in the input.
    ///
    /// Returns `None` when no matching entry exists (or clamps at the oldest match).
    pub fn step_older(&mut self, current_input: &str, store: &QueryHistoryStore) -> Option<String> {
        if self.cursor.is_none() {
            self.draft_query = Some(current_input.to_string());
            self.prefix_filter = if current_input.is_empty() {
                None
            } else {
                Some(current_input.to_string())
            };
        }

        let entries = store.snapshot_arc();
        let target_idx = self.cursor.map_or(0, |idx| idx + 1);

        if self.prefix_filter.is_none() {
            if entries.is_empty() {
                if self.cursor.is_none() {
                    self.reset();
                }
                return None;
            }
            let clamped = target_idx.min(entries.len() - 1);
            self.cursor = Some(clamped);
            return Some(entries[clamped].query.clone());
        }

        let mut last_seen: Option<(usize, &str)> = None;
        for (idx, query) in matching_iter(&entries, self.prefix_filter.as_deref()).enumerate() {
            if idx == target_idx {
                self.cursor = Some(idx);
                return Some(query.to_owned());
            }
            last_seen = Some((idx, query));
        }

        match last_seen {
            None => {
                if self.cursor.is_none() {
                    self.reset();
                }
                None
            }
            Some((last_idx, query)) => {
                self.cursor = Some(last_idx);
                Some(query.to_owned())
            }
        }
    }

    /// Steps one entry newer in history, restoring the saved draft past index `0`.
    ///
    /// Returns `None` when the navigator is not currently active.
    pub fn step_newer(&mut self, store: &QueryHistoryStore) -> Option<String> {
        let idx = self.cursor?;
        if idx == 0 {
            let draft = self.draft_query.take().unwrap_or_default();
            self.reset();
            return Some(draft);
        }

        let entries = store.snapshot_arc();
        if self.prefix_filter.is_none() {
            if entries.is_empty() {
                let draft = self.draft_query.take().unwrap_or_default();
                self.reset();
                return Some(draft);
            }
            let next_idx = (idx - 1).min(entries.len() - 1);
            self.cursor = Some(next_idx);
            return Some(entries[next_idx].query.clone());
        }

        let mut last_seen: Option<(usize, &str)> = None;
        for (cand_idx, query) in matching_iter(&entries, self.prefix_filter.as_deref())
            .enumerate()
            .take(idx)
        {
            last_seen = Some((cand_idx, query));
        }

        match last_seen {
            None => {
                let draft = self.draft_query.take().unwrap_or_default();
                self.reset();
                Some(draft)
            }
            Some((next_idx, query)) => {
                self.cursor = Some(next_idx);
                Some(query.to_owned())
            }
        }
    }

    /// Clears navigation state when the user edits the input, submits, or closes the launcher.
    pub fn reset(&mut self) {
        self.draft_query = None;
        self.prefix_filter = None;
        self.cursor = None;
    }
}

fn matching_iter<'a>(
    entries: &'a [QueryHistoryEntry],
    prefix_filter: Option<&'a str>,
) -> impl Iterator<Item = &'a str> + 'a {
    entries.iter().filter_map(move |entry| match prefix_filter {
        None => Some(entry.query.as_str()),
        Some(prefix) => strip_prefix_case_insensitive(&entry.query, prefix)
            .filter(|rest| !rest.is_empty())
            .map(|_| entry.query.as_str()),
    })
}
