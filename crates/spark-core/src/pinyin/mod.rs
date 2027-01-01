//! Toneless Mandarin readings for filename search.
//!
//! The embedded table is generated from the MIT-licensed
//! [pinyin-data](https://github.com/mozillazg/pinyin-data) `pinyin.txt`
//! (version 0.16.2). Characters in `U+4E00..=U+9FFF` keep a primary syllable
//! and at most one alternate. Further readings are omitted. A few common
//! polyphonic characters (`重` `长` `行` `和` `参`) use a fixed pair so the
//! second dictionary reading cannot crowd out the pronunciation people type.

mod table;

use table::reading_of;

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
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return None;
    }
    let lowered = name.to_lowercase();
    if lowered.starts_with(&query) {
        return Some(MatchClass::ExactPrefix);
    }
    if !query.is_ascii() {
        return lowered.contains(&query).then_some(MatchClass::HanSubstring);
    }
    if mode == MatchMode::Search && lowered.contains(&query) {
        return Some(MatchClass::LiteralSubstring);
    }
    if query.len() < 2 && mode == MatchMode::Search {
        return None;
    }
    if !query.bytes().all(|byte| byte.is_ascii_lowercase()) {
        return None;
    }
    let chars: Vec<char> = name.chars().collect();
    let starts = anchor_starts(&chars, query.len(), mode);
    if starts
        .iter()
        .any(|start| matches_full(&chars, *start, &query))
    {
        return Some(MatchClass::FullPinyin);
    }
    if starts
        .iter()
        .any(|start| matches_initials(&chars, *start, &query))
    {
        return Some(MatchClass::Initials);
    }
    None
}

fn anchor_starts(chars: &[char], query_len: usize, mode: MatchMode) -> Vec<usize> {
    let mut starts = Vec::new();
    let mut previous_han = false;
    for (index, ch) in chars.iter().enumerate() {
        let han = reading_of(*ch).is_some();
        if han && !previous_han {
            starts.push(index);
            if mode == MatchMode::Search && query_len == 2 {
                break;
            }
        }
        previous_han = han;
    }
    starts
}

fn matches_full(chars: &[char], start: usize, query: &str) -> bool {
    fn rec(chars: &[char], ci: usize, query: &str, qi: usize) -> bool {
        if qi >= query.len() {
            return true;
        }
        if ci >= chars.len() {
            return false;
        }
        let ch = chars[ci];
        if let Some(reading) = reading_of(ch) {
            return step(chars, ci, query, qi, reading.primary)
                || reading
                    .alternate
                    .is_some_and(|alternate| step(chars, ci, query, qi, alternate));
        }
        if ch.is_ascii_alphabetic() {
            if query.as_bytes()[qi] == (ch as u8).to_ascii_lowercase() {
                return rec(chars, ci + 1, query, qi + 1);
            }
            return false;
        }
        rec(chars, ci + 1, query, qi)
    }

    fn step(chars: &[char], ci: usize, query: &str, qi: usize, syllable: &str) -> bool {
        let rest = &query[qi..];
        if rest.starts_with(syllable) {
            rec(chars, ci + 1, query, qi + syllable.len())
        } else {
            syllable.starts_with(rest)
        }
    }

    rec(chars, start, query, 0)
}

fn matches_initials(chars: &[char], start: usize, query: &str) -> bool {
    fn rec(chars: &[char], ci: usize, query: &[u8], qi: usize) -> bool {
        if qi >= query.len() {
            return true;
        }
        if ci >= chars.len() {
            return false;
        }
        if let Some(reading) = reading_of(chars[ci]) {
            let wanted = query[qi];
            let primary = reading.primary.as_bytes()[0];
            if primary == wanted && rec(chars, ci + 1, query, qi + 1) {
                return true;
            }
            if let Some(alternate) = reading.alternate {
                let initial = alternate.as_bytes()[0];
                if initial != primary && initial == wanted && rec(chars, ci + 1, query, qi + 1) {
                    return true;
                }
            }
            return false;
        }
        rec(chars, ci + 1, query, qi)
    }

    rec(chars, start, query.as_bytes(), 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn class(name: &str, query: &str, mode: MatchMode) -> Option<MatchClass> {
        match_name(name, query, mode)
    }

    #[test]
    fn bands_stay_wider_than_the_usage_boost() {
        assert_eq!(MatchClass::ExactPrefix.base(), 8_000);
        assert_eq!(MatchClass::HanSubstring.base(), 6_000);
        assert_eq!(MatchClass::FullPinyin.base(), 4_000);
        assert_eq!(MatchClass::Initials.base(), 2_000);
        assert_eq!(
            MatchClass::ExactPrefix.base() - MatchClass::HanSubstring.base(),
            2_000
        );
        assert_eq!(
            MatchClass::HanSubstring.base() - MatchClass::FullPinyin.base(),
            2_000
        );
        assert_eq!(
            MatchClass::FullPinyin.base() - MatchClass::Initials.base(),
            2_000
        );
        assert!(MatchClass::Initials.base() - 699 > MatchClass::LiteralSubstring.base());
        assert!(MatchClass::ExactPrefix < MatchClass::HanSubstring);
        assert!(MatchClass::Initials < MatchClass::LiteralSubstring);
    }

    #[test]
    fn project_names_match_full_pinyin_initials_and_reject_mid_syllable() {
        assert_eq!(
            class("项目计划.md", "xiangmu", MatchMode::Search),
            Some(MatchClass::FullPinyin)
        );
        assert_eq!(
            class("项目计划.md", "xiangm", MatchMode::Search),
            Some(MatchClass::FullPinyin)
        );
        assert_eq!(
            class("项目计划.md", "XM", MatchMode::Browse),
            Some(MatchClass::Initials)
        );
        assert_eq!(
            class("项目计划.md", "xmjh", MatchMode::Search),
            Some(MatchClass::Initials)
        );
        assert_eq!(class("项目计划.md", "angmu", MatchMode::Search), None);
        assert_eq!(class("项目", "x", MatchMode::Search), None);
        assert_eq!(
            class("项目", "x", MatchMode::Browse),
            Some(MatchClass::FullPinyin)
        );
        assert_eq!(
            class("文档", "wd", MatchMode::Search),
            Some(MatchClass::Initials)
        );
        assert_eq!(
            class("文档", "wendang", MatchMode::Search),
            Some(MatchClass::FullPinyin)
        );
        assert_eq!(
            class("文档", "wend", MatchMode::Browse),
            Some(MatchClass::FullPinyin)
        );
        assert_eq!(class("文档", "dang", MatchMode::Search), None);
        assert_eq!(
            class("一", "yi", MatchMode::Browse),
            Some(MatchClass::FullPinyin)
        );
    }

    #[test]
    fn polyphonic_pairs_match_and_third_readings_do_not() {
        for (name, query) in [
            ("重", "zhong"),
            ("重", "chong"),
            ("长", "chang"),
            ("长", "zhang"),
            ("行", "xing"),
            ("行", "hang"),
            ("重庆", "chongqing"),
            ("重庆", "zhongqing"),
            ("重庆", "cq"),
            ("重庆", "zq"),
            ("银行", "yh"),
            ("银行", "yinhang"),
            ("行动", "xd"),
            ("长城", "changcheng"),
            ("成长", "chengzhang"),
            ("成长", "cz"),
        ] {
            assert!(
                class(name, query, MatchMode::Browse).is_some(),
                "{name} should match {query}"
            );
        }
        assert_eq!(class("重", "tong", MatchMode::Browse), None);
        assert_eq!(class("行", "heng", MatchMode::Browse), None);
        assert_eq!(
            class("重庆", "cq", MatchMode::Search),
            Some(MatchClass::Initials)
        );
    }

    #[test]
    fn anchors_skip_leading_noise_but_not_an_earlier_han_run() {
        assert_eq!(
            class("2024项目.pdf", "xm", MatchMode::Search),
            Some(MatchClass::Initials)
        );
        assert_eq!(
            class("2024项目.pdf", "xiangmu", MatchMode::Search),
            Some(MatchClass::FullPinyin)
        );
        assert_eq!(class("备份项目.md", "xm", MatchMode::Search), None);
        assert_eq!(class("备份项目.md", "xiangmu", MatchMode::Search), None);
        assert_eq!(class("备份-项目.md", "xm", MatchMode::Search), None);
        assert_eq!(
            class("备份-项目.md", "xm", MatchMode::Browse),
            Some(MatchClass::Initials)
        );
        assert_eq!(
            class("备份-项目.md", "xiangmu", MatchMode::Search),
            Some(MatchClass::FullPinyin)
        );
        assert_eq!(class("about.txt", "xm", MatchMode::Search), None);
        assert_eq!(class("about.txt", "ou", MatchMode::Browse), None);
        assert_eq!(
            class("about.txt", "ou", MatchMode::Search),
            Some(MatchClass::LiteralSubstring)
        );
        assert_eq!(
            class("项目plan.md", "xiangmuplan", MatchMode::Search),
            Some(MatchClass::FullPinyin)
        );
        assert_eq!(class("项目plan.md", "xmp", MatchMode::Search), None);
        assert_eq!(
            class("项-目", "xiangmu", MatchMode::Search),
            Some(MatchClass::FullPinyin)
        );
        assert_eq!(
            class("项目计划.md", "计划", MatchMode::Browse),
            Some(MatchClass::HanSubstring)
        );
        assert_eq!(
            class("项目计划.md", "项目", MatchMode::Browse),
            Some(MatchClass::ExactPrefix)
        );
    }
}
