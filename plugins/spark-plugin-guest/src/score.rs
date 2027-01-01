use nucleo_matcher::pattern::{CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Config, Matcher, Utf32Str};

pub struct Scorer {
    matcher: Matcher,
    pattern: Pattern,
    needle: String,
    empty: bool,
}

impl Scorer {
    pub fn new(query: &str) -> Self {
        let trimmed = query.trim();
        let empty = trimmed.is_empty();
        Self {
            matcher: Matcher::new(Config::DEFAULT),
            pattern: Pattern::parse(trimmed, CaseMatching::Smart, Normalization::Smart),
            needle: trimmed.to_ascii_lowercase(),
            empty,
        }
    }

    pub fn score(&mut self, fields: &[&str]) -> Option<i64> {
        if self.empty {
            return Some(1);
        }
        let mut best: Option<u32> = None;
        let mut buf = Vec::new();
        for field in fields {
            let field = field.trim();
            if field.is_empty() {
                continue;
            }
            buf.clear();
            let haystack = Utf32Str::new(field, &mut buf);
            if let Some(score) = self.pattern.score(haystack, &mut self.matcher) {
                best = Some(best.map_or(score, |current| current.max(score)));
            } else if field.to_ascii_lowercase().contains(&self.needle) {
                best = Some(best.map_or(50, |current| current.max(50)));
            }
        }
        best.map(i64::from)
    }
}

pub fn fuzzy_score(query: &str, fields: &[&str]) -> Option<i64> {
    Scorer::new(query).score(fields)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_query_scores_everything_and_misses_stay_none() {
        assert_eq!(fuzzy_score("   ", &["alpha"]), Some(1));
        assert_eq!(fuzzy_score("zzz", &["alpha", ""]), None);
        assert!(fuzzy_score("rock", &["rocket", "emoji"]).is_some());
        assert_eq!(fuzzy_score("ROCK", &["a rocket ship"]), Some(50));
    }
}
