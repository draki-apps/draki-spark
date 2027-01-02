//! Zsh-style persistent query history, inline ghost autosuggestions, and fuzzy reverse search.

mod autosuggest;
mod filter;
mod navigator;
mod search;
mod search_score;
mod store;
mod store_sql;

#[cfg(test)]
mod tests;

pub use autosuggest::{AutosuggestEngine, AutosuggestMatch};
pub use filter::{
    DEFAULT_MAX_CHARS, DEFAULT_MAX_ENTRIES, DEFAULT_MIN_CHARS, DEFAULT_SENSITIVE_TRIGGERS,
    is_sensitive_trigger, looks_like_secret, normalize_query, should_record,
};
pub use navigator::HistoryNavigator;
pub use search::{HistoryMatchKind, HistorySearchHit, search_history};
pub use store::{QueryHistoryConfig, QueryHistoryEntry, QueryHistoryStore};
