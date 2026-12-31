//! Toneless Mandarin readings for filename search.
//!
//! The embedded table is generated from the MIT-licensed
//! [pinyin-data](https://github.com/mozillazg/pinyin-data) `pinyin.txt`
//! (version 0.16.2). Characters in `U+4E00..=U+9FFF` keep a primary syllable
//! and at most one alternate. Further readings are omitted. A few common
//! polyphonic characters (`重` `长` `行` `和` `参`) use a fixed pair so the
//! second dictionary reading cannot crowd out the pronunciation people type.

use std::sync::OnceLock;

const RANGE_START: u32 = 0x4E00;
const RANGE_END: u32 = 0x9FFF;
const RANGE_LEN: usize = (RANGE_END - RANGE_START + 1) as usize;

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

struct Reading<'a> {
    primary: &'a str,
    alternate: Option<&'a str>,
}

struct Table {
    syllables: Vec<&'static str>,
    primary: &'static [u8],
    extras: Vec<(u16, u16)>,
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
    if query.chars().any(|ch| !ch.is_ascii()) {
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

fn reading_of(ch: char) -> Option<Reading<'static>> {
    let cp = u32::from(ch);
    if !(RANGE_START..=RANGE_END).contains(&cp) {
        return None;
    }
    let table = table();
    let offset = (cp - RANGE_START) as usize;
    let id = u16::from_le_bytes([table.primary[offset * 2], table.primary[offset * 2 + 1]]);
    let primary = table.syllable(id)?;
    let alternate = table
        .extras
        .binary_search_by_key(&(offset as u16), |item| item.0)
        .ok()
        .and_then(|index| table.syllable(table.extras[index].1));
    Some(Reading { primary, alternate })
}

fn table() -> &'static Table {
    static TABLE: OnceLock<Table> = OnceLock::new();
    TABLE.get_or_init(|| parse_table(include_bytes!("pinyin.bin")).expect("embedded pinyin table"))
}

fn parse_table(bytes: &'static [u8]) -> Result<Table, &'static str> {
    if bytes.len() < 12 || &bytes[..4] != b"SPKY" {
        return Err("bad pinyin header");
    }
    let version = u16::from_le_bytes([bytes[4], bytes[5]]);
    if version != 1 {
        return Err("unsupported pinyin table");
    }
    let syllable_count = u16::from_le_bytes([bytes[6], bytes[7]]) as usize;
    let blob_len = u32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]) as usize;
    let mut cursor = 12;
    let blob_end = cursor + blob_len;
    if blob_end > bytes.len() {
        return Err("truncated pinyin syllables");
    }
    let mut syllables = Vec::with_capacity(syllable_count + 1);
    syllables.push("");
    while cursor < blob_end {
        let len = bytes[cursor] as usize;
        cursor += 1;
        if len == 0 || cursor + len > blob_end {
            return Err("bad pinyin syllable");
        }
        let syllable = std::str::from_utf8(&bytes[cursor..cursor + len]).map_err(|_| "syllable")?;
        if !syllable.bytes().all(|byte| byte.is_ascii_lowercase()) {
            return Err("syllable is not toneless pinyin");
        }
        syllables.push(syllable);
        cursor += len;
    }
    if syllables.len() != syllable_count + 1 {
        return Err("syllable count");
    }
    let primary_bytes = RANGE_LEN * 2;
    if cursor + primary_bytes > bytes.len() {
        return Err("truncated primary readings");
    }
    let primary = &bytes[cursor..cursor + primary_bytes];
    cursor += primary_bytes;
    if cursor + 4 > bytes.len() {
        return Err("truncated alternate count");
    }
    let extra_count = u32::from_le_bytes([
        bytes[cursor],
        bytes[cursor + 1],
        bytes[cursor + 2],
        bytes[cursor + 3],
    ]) as usize;
    cursor += 4;
    if cursor + extra_count * 4 != bytes.len() {
        return Err("truncated alternate readings");
    }
    let mut extras = Vec::with_capacity(extra_count);
    let mut previous = 0_u16;
    for index in 0..extra_count {
        let offset = u16::from_le_bytes([bytes[cursor], bytes[cursor + 1]]);
        let syllable_id = u16::from_le_bytes([bytes[cursor + 2], bytes[cursor + 3]]);
        if index > 0 && offset < previous {
            return Err("alternate readings are not sorted");
        }
        if offset as usize >= RANGE_LEN
            || syllable_id == 0
            || syllable_id as usize >= syllables.len()
        {
            return Err("bad alternate reading");
        }
        previous = offset;
        extras.push((offset, syllable_id));
        cursor += 4;
    }
    Ok(Table {
        syllables,
        primary,
        extras,
    })
}

impl Table {
    fn syllable(&self, id: u16) -> Option<&'static str> {
        self.syllables
            .get(usize::from(id))
            .copied()
            .filter(|syllable| !syllable.is_empty())
    }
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
