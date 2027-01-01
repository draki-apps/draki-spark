//! Embedded toneless pinyin syllable table.

use std::sync::OnceLock;

const RANGE_START: u32 = 0x4E00;
const RANGE_END: u32 = 0x9FFF;
const RANGE_LEN: usize = (RANGE_END - RANGE_START + 1) as usize;

pub(super) struct Reading<'a> {
    pub(super) primary: &'a str,
    pub(super) alternate: Option<&'a str>,
}

struct Table {
    syllables: Vec<&'static str>,
    primary: &'static [u8],
    extras: Vec<(u16, u16)>,
}

pub(super) fn reading_of(ch: char) -> Option<Reading<'static>> {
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
    TABLE.get_or_init(|| {
        parse_table(include_bytes!("../pinyin.bin")).expect("embedded pinyin table")
    })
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
