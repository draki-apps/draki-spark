//! Pure-Rust gate that runs before a global plugin is allowed to start.
//!
//! Empty input never matches. `require_context` strictly gates the plugin: every listed context
//! kind (`selection`, `directory`, `browser`, `window`) must hold before any text rules are
//! evaluated. Extensions constrain only the `selection` context. When text rules are also present,
//! both `require_context` and at least one text rule (`prefixes`, `exact_keywords`, `keywords`,
//! `hex_lengths`, or `base64_min_len`) must match.

use std::path::{Path, PathBuf};

use serde::Deserialize;

/// Optional `[global_match]` table. Absent means every non-empty global query still wakes it.
#[derive(Debug, Clone, Deserialize, PartialEq, Eq, Default)]
pub struct GlobalMatchManifest {
    #[serde(default)]
    pub min_chars: usize,
    #[serde(default)]
    pub prefixes: Vec<String>,
    #[serde(default)]
    pub keywords: Vec<String>,
    #[serde(default)]
    pub exact_keywords: Vec<String>,
    #[serde(default)]
    pub require_context: Vec<String>,
    #[serde(default)]
    pub extensions: Vec<String>,
    #[serde(default)]
    pub hex_lengths: Vec<usize>,
    #[serde(default)]
    pub base64_min_len: Option<usize>,
}

/// Host facts the matcher can see without waking Wasm.
#[derive(Debug, Clone, Copy, Default)]
pub struct MatchEnv<'a> {
    pub active_dir: Option<&'a Path>,
    pub selected_files: &'a [PathBuf],
    pub browser: bool,
    pub window: bool,
}

/// Pre-normalized query terms shared across all global plugins on a single keystroke.
pub(crate) struct PreparedQuery<'a> {
    trimmed: &'a str,
    char_count: usize,
    lower: String,
    phrase: String,
    hex_len: Option<usize>,
    base64_len: Option<usize>,
    selected_exts: Vec<String>,
}

impl<'a> PreparedQuery<'a> {
    pub(crate) fn new(terms: &'a str, selected_files: &[PathBuf]) -> Self {
        let trimmed = terms.trim();
        if trimmed.is_empty() {
            return Self {
                trimmed,
                char_count: 0,
                lower: String::new(),
                phrase: String::new(),
                hex_len: None,
                base64_len: None,
                selected_exts: Vec::new(),
            };
        }
        let selected_exts = if selected_files.is_empty() {
            Vec::new()
        } else {
            selected_files.iter().filter_map(|p| file_ext(p)).collect()
        };
        Self {
            trimmed,
            char_count: trimmed.chars().count(),
            lower: trimmed.to_lowercase(),
            phrase: normalize_phrase(trimmed),
            hex_len: hex_compact_len(trimmed),
            base64_len: base64_compact_len(trimmed),
            selected_exts,
        }
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.trimmed.is_empty()
    }
}

#[derive(Debug, Clone)]
enum CompiledKeyword {
    Token(String),
    Substring(String),
}

/// Precompiled `[global_match]` representation for zero-allocation per-plugin evaluation.
#[derive(Debug, Clone)]
pub(crate) struct CompiledGlobalMatch {
    min_chars: usize,
    require_selection: bool,
    require_directory: bool,
    require_browser: bool,
    require_window: bool,
    has_unknown_context: bool,
    extensions: Vec<String>,
    prefixes: Vec<String>,
    exact_keywords: Vec<String>,
    keywords: Vec<CompiledKeyword>,
    hex_lengths: Vec<usize>,
    base64_min_len: Option<usize>,
    has_text_rules: bool,
}

impl CompiledGlobalMatch {
    pub(crate) fn compile(manifest: &GlobalMatchManifest) -> Self {
        let mut require_selection = false;
        let mut require_directory = false;
        let mut require_browser = false;
        let mut require_window = false;
        let mut has_unknown_context = false;
        for kind in &manifest.require_context {
            match kind.trim().to_ascii_lowercase().as_str() {
                "selection" => require_selection = true,
                "directory" => require_directory = true,
                "browser" => require_browser = true,
                "window" => require_window = true,
                _ => has_unknown_context = true,
            }
        }
        let prefixes: Vec<String> = manifest
            .prefixes
            .iter()
            .map(|prefix| prefix.trim().to_lowercase())
            .filter(|prefix| !prefix.is_empty())
            .collect();
        let exact_keywords: Vec<String> = manifest
            .exact_keywords
            .iter()
            .map(|keyword| normalize_phrase(keyword))
            .filter(|keyword| !keyword.is_empty())
            .collect();
        let keywords: Vec<CompiledKeyword> = manifest
            .keywords
            .iter()
            .filter_map(|raw| {
                let keyword = raw.trim().to_lowercase();
                if keyword.is_empty() {
                    return None;
                }
                if keyword.chars().any(|ch| !ch.is_ascii_alphanumeric()) {
                    Some(CompiledKeyword::Substring(keyword))
                } else {
                    Some(CompiledKeyword::Token(keyword))
                }
            })
            .collect();
        let has_text_rules = manifest.has_text_rules();
        Self {
            min_chars: manifest.min_chars,
            require_selection,
            require_directory,
            require_browser,
            require_window,
            has_unknown_context,
            extensions: normalized_exts(&manifest.extensions),
            prefixes,
            exact_keywords,
            keywords,
            hex_lengths: manifest.hex_lengths.clone(),
            base64_min_len: manifest.base64_min_len,
            has_text_rules,
        }
    }

    pub(crate) fn matches_prepared(&self, query: &PreparedQuery<'_>, env: &MatchEnv<'_>) -> bool {
        if query.is_empty() || query.char_count < self.min_chars || self.has_unknown_context {
            return false;
        }
        if self.require_directory && env.active_dir.is_none() {
            return false;
        }
        if self.require_browser && !env.browser {
            return false;
        }
        if self.require_window && !env.window {
            return false;
        }
        if self.require_selection && !self.selection_hit_prepared(env.selected_files, query) {
            return false;
        }
        !self.has_text_rules || self.text_hit_prepared(query)
    }

    fn selection_hit_prepared(&self, files: &[PathBuf], query: &PreparedQuery<'_>) -> bool {
        if files.is_empty() {
            return false;
        }
        if self.extensions.is_empty() {
            return true;
        }
        query
            .selected_exts
            .iter()
            .any(|ext| self.extensions.iter().any(|wanted| wanted == ext))
    }

    fn text_hit_prepared(&self, query: &PreparedQuery<'_>) -> bool {
        if self
            .prefixes
            .iter()
            .any(|prefix| query.lower.starts_with(prefix.as_str()))
        {
            return true;
        }
        if self.exact_keywords.contains(&query.phrase) {
            return true;
        }
        if self.keywords.iter().any(|keyword| match keyword {
            CompiledKeyword::Substring(sub) => query.lower.contains(sub.as_str()),
            CompiledKeyword::Token(tok) => query
                .phrase
                .split(|ch: char| !ch.is_ascii_alphanumeric())
                .any(|token| token == tok),
        }) {
            return true;
        }
        if !self.hex_lengths.is_empty()
            && query
                .hex_len
                .is_some_and(|len| self.hex_lengths.contains(&len))
        {
            return true;
        }
        match (self.base64_min_len, query.base64_len) {
            (Some(min_len), Some(len)) => len >= min_len,
            _ => false,
        }
    }
}

impl GlobalMatchManifest {
    /// False when `terms` is empty, shorter than `min_chars`, or `require_context` is unsatisfied.
    pub fn matches(&self, terms: &str, env: &MatchEnv<'_>) -> bool {
        let prepared = PreparedQuery::new(terms, env.selected_files);
        if prepared.is_empty() {
            return false;
        }
        CompiledGlobalMatch::compile(self).matches_prepared(&prepared, env)
    }

    fn has_text_rules(&self) -> bool {
        !self.prefixes.is_empty()
            || !self.keywords.is_empty()
            || !self.exact_keywords.is_empty()
            || !self.hex_lengths.is_empty()
            || self.base64_min_len.is_some()
    }
}

fn hex_compact_len(trimmed: &str) -> Option<usize> {
    let mut len = 0usize;
    for ch in trimmed.chars() {
        if ch.is_whitespace() {
            continue;
        }
        if !ch.is_ascii_hexdigit() {
            return None;
        }
        len += 1;
    }
    (len >= 2).then_some(len)
}

fn base64_compact_len(trimmed: &str) -> Option<usize> {
    let mut len = 0usize;
    let mut trailing_pad = 0usize;
    for ch in trimmed.chars() {
        if ch.is_whitespace() {
            continue;
        }
        if !ch.is_ascii() {
            return None;
        }
        let byte = ch as u8;
        let is_b64_char = byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'/' | b'=');
        if !is_b64_char {
            return None;
        }
        len += 1;
        if byte == b'=' {
            trailing_pad += 1;
        } else {
            trailing_pad = 0;
        }
    }
    (len > 0 && len.is_multiple_of(4) && trailing_pad <= 2).then_some(len)
}

fn normalize_phrase(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut spaced = false;
    for ch in text.trim().chars() {
        if ch.is_whitespace() {
            if !out.is_empty() {
                spaced = true;
            }
            continue;
        }
        if spaced {
            out.push(' ');
            spaced = false;
        }
        out.extend(ch.to_lowercase());
    }
    out
}

fn normalized_exts(extensions: &[String]) -> Vec<String> {
    extensions
        .iter()
        .map(|ext| ext.trim().trim_start_matches('.').to_ascii_lowercase())
        .filter(|ext| !ext.is_empty())
        .collect()
}

fn file_ext(path: &Path) -> Option<String> {
    path.extension()
        .and_then(|ext| ext.to_str())
        .map(|ext| ext.trim().trim_start_matches('.').to_ascii_lowercase())
        .filter(|ext| !ext.is_empty())
}

#[cfg(test)]
#[path = "global_match_tests.rs"]
mod tests;
