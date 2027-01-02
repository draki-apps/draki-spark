//! Stateful Zsh-style `up-line-or-search` / `down-line-or-search` history navigator.

use super::autosuggest::strip_prefix_case_insensitive;
use super::store::QueryHistoryStore;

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
    /// Returns `None` when no matching entry exists (or already at the oldest match).
    pub fn step_older(&mut self, current_input: &str, store: &QueryHistoryStore) -> Option<String> {
        if self.cursor.is_none() {
            self.draft_query = Some(current_input.to_string());
            self.prefix_filter = if current_input.is_empty() {
                None
            } else {
                Some(current_input.to_string())
            };
        }

        let candidates = self.matching_queries(store);
        if candidates.is_empty() {
            if self.cursor.is_none() {
                self.reset();
            }
            return None;
        }

        let next_idx = match self.cursor {
            None => 0,
            Some(idx) => {
                if idx + 1 >= candidates.len() {
                    return Some(candidates[idx].clone());
                }
                idx + 1
            }
        };
        self.cursor = Some(next_idx);
        Some(candidates[next_idx].clone())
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
        let candidates = self.matching_queries(store);
        let next_idx = (idx - 1).min(candidates.len().saturating_sub(1));
        if candidates.is_empty() {
            let draft = self.draft_query.take().unwrap_or_default();
            self.reset();
            return Some(draft);
        }
        self.cursor = Some(next_idx);
        Some(candidates[next_idx].clone())
    }

    /// Clears navigation state when the user edits the input, submits, or closes the launcher.
    pub fn reset(&mut self) {
        self.draft_query = None;
        self.prefix_filter = None;
        self.cursor = None;
    }

    fn matching_queries(&self, store: &QueryHistoryStore) -> Vec<String> {
        let snapshot = store.snapshot();
        match self.prefix_filter.as_deref() {
            None => snapshot.into_iter().map(|entry| entry.query).collect(),
            Some(prefix) => snapshot
                .into_iter()
                .filter(|entry| {
                    strip_prefix_case_insensitive(&entry.query, prefix)
                        .is_some_and(|rest| !rest.is_empty())
                })
                .map(|entry| entry.query)
                .collect(),
        }
    }
}
