//! Embedded toneless Mandarin pinyin matching reused from `spark-core`.

use std::sync::OnceLock;

const RANGE_START: u32 = 0x4E00;
const RANGE_END: u32 = 0x9FFF;
const RANGE_LEN: usize = (RANGE_END - RANGE_START + 1) as usize;

struct Reading<'a> {
    primary: &'a str,
    alternate: Option<&'a str>,
}

struct Table {
    syllables: Vec<&'static str>,
    primary: &'static [u8],
    extras: Vec<(u16, u16)>,
}

impl Table {
    fn syllable(&self, id: u16) -> Option<&'static str> {
        let s = *self.syllables.get(id as usize)?;
        (!s.is_empty()).then_some(s)
    }
}

/// Returns a score boost when `query` matches `name` via full pinyin or pinyin initials.
pub fn match_pinyin_score(name: &str, query: &str) -> Option<i64> {
    let query = query.trim().to_ascii_lowercase();
    if query.len() < 2 || !query.bytes().all(|b| b.is_ascii_lowercase()) {
        return None;
    }
    let chars: Vec<char> = name.chars().collect();
    let mut starts = Vec::new();
    let mut prev_han = false;
    for (idx, ch) in chars.iter().enumerate() {
        let is_han = reading_of(*ch).is_some();
        if is_han && !prev_han {
            starts.push(idx);
        }
        prev_han = is_han;
    }
    if starts.is_empty() {
        return None;
    }
    if starts
        .iter()
        .any(|start| matches_full(&chars, *start, &query))
    {
        return Some(4_200);
    }
    if starts
        .iter()
        .any(|start| matches_initials(&chars, *start, query.as_bytes()))
    {
        return Some(2_600);
    }
    None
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
                    .is_some_and(|alt| step(chars, ci, query, qi, alt));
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

fn matches_initials(chars: &[char], start: usize, query: &[u8]) -> bool {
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
            if let Some(alt) = reading.alternate {
                let initial = alt.as_bytes()[0];
                if initial != primary && initial == wanted && rec(chars, ci + 1, query, qi + 1) {
                    return true;
                }
            }
            return false;
        }
        rec(chars, ci + 1, query, qi)
    }

    rec(chars, start, query, 0)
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
        .and_then(|idx| table.syllable(table.extras[idx].1));
    Some(Reading { primary, alternate })
}

fn table() -> &'static Table {
    static TABLE: OnceLock<Table> = OnceLock::new();
    TABLE.get_or_init(|| {
        parse_table(include_bytes!("../../spark-core/src/pinyin.bin"))
            .expect("embedded pinyin.bin table")
    })
}

fn parse_table(bytes: &'static [u8]) -> Result<Table, &'static str> {
    if bytes.len() < 12 || &bytes[..4] != b"SPKY" {
        return Err("bad pinyin header");
    }
    let version = u16::from_le_bytes([bytes[4], bytes[5]]);
    if version != 1 {
        return Err("unsupported pinyin version");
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
        let s = std::str::from_utf8(&bytes[cursor..cursor + len]).map_err(|_| "utf8")?;
        syllables.push(s);
        cursor += len;
    }
    let primary_len = RANGE_LEN * 2;
    let primary_end = blob_end + primary_len;
    if primary_end + 4 > bytes.len() {
        return Err("truncated primary table");
    }
    let primary = &bytes[blob_end..primary_end];
    let extra_count = u32::from_le_bytes([
        bytes[primary_end],
        bytes[primary_end + 1],
        bytes[primary_end + 2],
        bytes[primary_end + 3],
    ]) as usize;
    let mut extras = Vec::with_capacity(extra_count);
    let mut pos = primary_end + 4;
    for _ in 0..extra_count {
        if pos + 4 > bytes.len() {
            return Err("truncated extras");
        }
        let offset = u16::from_le_bytes([bytes[pos], bytes[pos + 1]]);
        let sid = u16::from_le_bytes([bytes[pos + 2], bytes[pos + 3]]);
        extras.push((offset, sid));
        pos += 4;
    }
    Ok(Table {
        syllables,
        primary,
        extras,
    })
}
