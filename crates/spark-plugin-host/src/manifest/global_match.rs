//! Pure-Rust gate that runs before a global plugin is allowed to start.
//!
//! Empty input never matches. When both text rules and context rules are present they are OR-ed:
//! a prefix, keyword, exact phrase, hex length, or base64 shape wakes the plugin on its own, and
//! so does a satisfied `require_context` together with a non-empty query. Context entries are
//! AND-ed. Extensions constrain only the `selection` context.
//!
//! `jwt-cert` therefore wakes on an `eyJ` prefix, a `jwt` keyword, OR a selected certificate
//! while the query is non-empty. `archive` wakes on a keyword OR any selected file with text.
//! `bookmarks` (`min_chars = 2` and no other rules) stays asleep for a single character.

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

impl GlobalMatchManifest {
    /// False when `terms` is empty or shorter than `min_chars`.
    pub fn matches(&self, terms: &str, env: &MatchEnv<'_>) -> bool {
        let trimmed = terms.trim();
        if trimmed.is_empty() || trimmed.chars().count() < self.min_chars {
            return false;
        }
        let text = self.text_hit(trimmed);
        let context = self.context_hit(env);
        match (self.has_text_rules(), !self.require_context.is_empty()) {
            (false, false) => true,
            (true, false) => text,
            (false, true) => context,
            (true, true) => text || context,
        }
    }

    fn has_text_rules(&self) -> bool {
        !self.prefixes.is_empty()
            || !self.keywords.is_empty()
            || !self.exact_keywords.is_empty()
            || !self.hex_lengths.is_empty()
            || self.base64_min_len.is_some()
    }

    fn text_hit(&self, trimmed: &str) -> bool {
        let lower = trimmed.to_lowercase();
        let phrase = normalize_phrase(trimmed);
        if self
            .prefixes
            .iter()
            .any(|prefix| lower.starts_with(&prefix.trim().to_lowercase()))
        {
            return true;
        }
        if self
            .exact_keywords
            .iter()
            .any(|keyword| phrase == normalize_phrase(keyword))
        {
            return true;
        }
        if self
            .keywords
            .iter()
            .any(|keyword| keyword_hit(&phrase, &lower, keyword))
        {
            return true;
        }
        if hex_hit(trimmed, &self.hex_lengths) {
            return true;
        }
        self.base64_min_len
            .is_some_and(|min_len| base64_hit(trimmed, min_len))
    }

    fn context_hit(&self, env: &MatchEnv<'_>) -> bool {
        !self.require_context.is_empty()
            && self
                .require_context
                .iter()
                .all(|kind| self.one_context(kind, env))
    }

    fn one_context(&self, kind: &str, env: &MatchEnv<'_>) -> bool {
        match kind.trim().to_ascii_lowercase().as_str() {
            "selection" => self.selection_hit(env.selected_files),
            "directory" => env.active_dir.is_some(),
            "browser" => env.browser,
            "window" => env.window,
            _ => false,
        }
    }

    fn selection_hit(&self, files: &[PathBuf]) -> bool {
        if files.is_empty() {
            return false;
        }
        let wanted = normalized_exts(&self.extensions);
        if wanted.is_empty() {
            return true;
        }
        files.iter().any(|path| {
            file_ext(path).is_some_and(|ext| wanted.iter().any(|wanted| wanted == &ext))
        })
    }
}

fn keyword_hit(phrase: &str, lower: &str, keyword: &str) -> bool {
    let keyword = keyword.trim().to_lowercase();
    if keyword.is_empty() {
        return false;
    }
    if keyword.chars().any(|ch| !ch.is_ascii_alphanumeric()) {
        return lower.contains(&keyword);
    }
    phrase
        .split(|ch: char| !ch.is_ascii_alphanumeric())
        .any(|token| token == keyword)
}

fn hex_hit(trimmed: &str, lengths: &[usize]) -> bool {
    if lengths.is_empty() {
        return false;
    }
    let compact: String = trimmed.chars().filter(|ch| !ch.is_whitespace()).collect();
    compact.len() >= 2
        && lengths.contains(&compact.len())
        && compact.chars().all(|ch| ch.is_ascii_hexdigit())
}

fn base64_hit(trimmed: &str, min_len: usize) -> bool {
    let compact: String = trimmed.chars().filter(|ch| !ch.is_whitespace()).collect();
    if compact.len() < min_len || !compact.len().is_multiple_of(4) {
        return false;
    }
    let pad = compact
        .bytes()
        .rev()
        .take_while(|byte| *byte == b'=')
        .count();
    pad <= 2
        && compact
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'/' | b'='))
}

fn normalize_phrase(text: &str) -> String {
    let mut out = String::new();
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
mod tests {
    use super::*;

    fn env<'a>(files: &'a [PathBuf], browser: bool) -> MatchEnv<'a> {
        MatchEnv {
            active_dir: None,
            selected_files: files,
            browser,
            window: false,
        }
    }

    fn jwt() -> GlobalMatchManifest {
        GlobalMatchManifest {
            prefixes: vec!["eyJ".into(), "-----BEGIN".into()],
            keywords: vec!["jwt".into(), "cert".into(), "x509".into(), "证书".into()],
            require_context: vec!["selection".into()],
            extensions: vec!["pem".into(), "crt".into(), "cer".into(), "der".into()],
            ..GlobalMatchManifest::default()
        }
    }

    fn archive() -> GlobalMatchManifest {
        GlobalMatchManifest {
            keywords: vec!["zip".into(), "unzip".into(), "压缩".into()],
            require_context: vec!["selection".into()],
            ..GlobalMatchManifest::default()
        }
    }

    #[test]
    fn empty_and_short_queries_never_wake() {
        let bookmarks = GlobalMatchManifest {
            min_chars: 2,
            ..GlobalMatchManifest::default()
        };
        let blank = env(&[], false);
        assert!(!bookmarks.matches("", &blank));
        assert!(!bookmarks.matches("   ", &blank));
        assert!(!bookmarks.matches("a", &blank));
        assert!(bookmarks.matches("ab", &blank));
        assert!(!jwt().matches("", &blank));
    }

    #[test]
    fn jwt_wakes_on_prefix_keyword_or_selected_certificate() {
        let matcher = jwt();
        let blank = env(&[], false);
        let header = ["ey", "JhbGci"].concat();
        assert!(matcher.matches(&header, &blank));
        assert!(matcher.matches("-----begin certificate", &blank));
        assert!(matcher.matches("decode this jwt", &blank));
        assert!(matcher.matches("校验证书", &blank));
        assert!(!matcher.matches("safari", &blank));
        let pem = vec![PathBuf::from("/tmp/id.PEM")];
        assert!(matcher.matches("x", &env(&pem, false)));
        let txt = vec![PathBuf::from("/tmp/notes.txt")];
        assert!(!matcher.matches("hello", &env(&txt, false)));
    }

    #[test]
    fn archive_wakes_on_keyword_or_any_selection_with_text() {
        let matcher = archive();
        let blank = env(&[], false);
        assert!(matcher.matches("unzip", &blank));
        assert!(matcher.matches("请压缩", &blank));
        assert!(!matcher.matches("safari", &blank));
        let file = vec![PathBuf::from("/tmp/report.bin")];
        assert!(matcher.matches("spark nomatch xyzzy!", &env(&file, false)));
        assert!(!matcher.matches("", &env(&file, false)));
    }

    #[test]
    fn browser_context_is_an_alternate_branch() {
        let matcher = GlobalMatchManifest {
            prefixes: vec!["otpauth://".into(), "pw".into()],
            exact_keywords: vec!["otp".into(), "totp".into()],
            require_context: vec!["browser".into()],
            ..GlobalMatchManifest::default()
        };
        assert!(matcher.matches("otp", &env(&[], false)));
        assert!(matcher.matches("pw unlock", &env(&[], false)));
        assert!(!matcher.matches("safari", &env(&[], false)));
        assert!(matcher.matches("safari", &env(&[], true)));
        assert!(!matcher.matches("OTP please", &env(&[], false)));
    }

    #[test]
    fn exact_keywords_do_not_match_substrings_and_hex_is_whole_query() {
        let matcher = GlobalMatchManifest {
            exact_keywords: vec!["top".into(), "cpu".into(), "进程".into()],
            keywords: vec!["port".into()],
            hex_lengths: vec![32, 40, 64, 128],
            base64_min_len: Some(16),
            ..GlobalMatchManifest::default()
        };
        let blank = env(&[], false);
        assert!(matcher.matches("CPU", &blank));
        assert!(matcher.matches("进程", &blank));
        assert!(!matcher.matches("desktop", &blank));
        assert!(!matcher.matches("top cpu", &blank));
        assert!(matcher.matches("port 3000", &blank));
        assert!(!matcher.matches("portrait", &blank));
        assert!(matcher.matches(&"ab".repeat(16), &blank));
        assert!(!matcher.matches("sha256", &blank));
        assert!(matcher.matches(&"QQ==".repeat(4), &blank));
    }

    #[test]
    fn ascii_keywords_are_words_and_phrases_are_substrings() {
        let matcher = GlobalMatchManifest {
            keywords: vec!["dark".into(), "wi-fi".into(), "左半".into()],
            ..GlobalMatchManifest::default()
        };
        let blank = env(&[], false);
        assert!(matcher.matches("dark mode", &blank));
        assert!(!matcher.matches("darkmode", &blank));
        assert!(matcher.matches("toggle wi-fi now", &blank));
        assert!(matcher.matches("窗口左半", &blank));
        assert!(!matcher.matches("safari", &blank));
    }
}
