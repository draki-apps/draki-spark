//! Draft-preserving Zsh `Alt+ArrowUp` / `Alt+ArrowDown` history navigator
//! and UTF-8 char-boundary case-insensitive prefix helpers.

use super::history::QueryHistoryStore;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HistoryNavigator {
    draft_query: Option<String>,
    prefix_filter: Option<String>,
    cursor: Option<usize>,
}

impl HistoryNavigator {
    pub fn is_active(&self) -> bool {
        self.cursor.is_some()
    }

    pub fn draft_query(&self) -> Option<&str> {
        self.draft_query.as_deref()
    }

    pub fn reset(&mut self) {
        self.draft_query = None;
        self.prefix_filter = None;
        self.cursor = None;
    }

    pub fn step_older(
        &mut self,
        current_input: &str,
        store: &QueryHistoryStore,
    ) -> Option<(String, usize, usize)> {
        if self.cursor.is_none() {
            self.draft_query = Some(current_input.to_string());
            self.prefix_filter = (!current_input.is_empty()).then(|| current_input.to_string());
        }
        let matches = self.matching_queries(store);
        if matches.is_empty() {
            if self.cursor.is_none() {
                self.reset();
            }
            return None;
        }
        let next = match self.cursor {
            None => 0,
            Some(idx) => (idx + 1).min(matches.len() - 1),
        };
        self.cursor = Some(next);
        Some((matches[next].clone(), next + 1, matches.len()))
    }

    pub fn step_newer(
        &mut self,
        store: &QueryHistoryStore,
    ) -> Option<(String, Option<(usize, usize)>)> {
        let idx = self.cursor?;
        if idx == 0 {
            let draft = self.draft_query.take().unwrap_or_default();
            self.reset();
            return Some((draft, None));
        }
        let matches = self.matching_queries(store);
        if matches.is_empty() {
            let draft = self.draft_query.take().unwrap_or_default();
            self.reset();
            return Some((draft, None));
        }
        let next = (idx - 1).min(matches.len() - 1);
        self.cursor = Some(next);
        Some((matches[next].clone(), Some((next + 1, matches.len()))))
    }

    fn matching_queries(&self, store: &QueryHistoryStore) -> Vec<String> {
        let mru = store.entries_mru();
        match self.prefix_filter.as_deref() {
            None => mru.into_iter().map(|e| e.query).collect(),
            Some(prefix) => mru
                .into_iter()
                .filter(|e| strip_prefix_ci(&e.query, prefix).is_some_and(|s| !s.is_empty()))
                .map(|e| e.query)
                .collect(),
        }
    }
}

pub fn accept_next_ghost_word(current_input: &str, full_query: &str) -> String {
    let Some(suffix) = strip_prefix_ci(full_query, current_input) else {
        return current_input.to_string();
    };
    if suffix.is_empty() {
        return current_input.to_string();
    }
    let mut end = suffix.len();
    let mut saw_word = false;
    for (idx, ch) in suffix.char_indices() {
        if !saw_word {
            if !ch.is_whitespace() {
                saw_word = true;
            }
            continue;
        }
        if ch.is_whitespace() || matches!(ch, '/' | '-' | '_' | ':') {
            end = idx;
            break;
        }
    }
    format!("{current_input}{}", &suffix[..end])
}

pub fn strip_prefix_ci<'a>(candidate: &'a str, prefix: &str) -> Option<&'a str> {
    let mut cand = candidate.char_indices();
    for p_ch in prefix.chars() {
        let (_, c_ch) = cand.next()?;
        if c_ch != p_ch && !c_ch.to_lowercase().eq(p_ch.to_lowercase()) {
            return None;
        }
    }
    let split = cand.next().map_or(candidate.len(), |(idx, _)| idx);
    candidate.get(split..)
}
