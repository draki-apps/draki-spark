//! Embedded toneless pinyin syllable table.

use std::sync::OnceLock;
#[cfg(test)]
use std::sync::atomic::{AtomicUsize, Ordering};

const RANGE_START: u32 = 0x4E00;
const RANGE_END: u32 = 0x9FFF;
const RANGE_LEN: usize = (RANGE_END - RANGE_START + 1) as usize;

#[cfg(test)]
static TABLE_LOOKUPS: AtomicUsize = AtomicUsize::new(0);

pub(super) struct Reading<'a> {
    pub(super) primary: &'a str,
    pub(super) alternate: Option<&'a str>,
}

struct Table {
    syllables: Vec<&'static str>,
    primary: &'static [u8],
    extras: &'static [u8],
    extra_count: usize,
}

#[inline]
pub(super) fn has_reading(ch: char) -> bool {
    let Some(offset) = han_offset(ch) else {
        return false;
    };
    #[cfg(test)]
    TABLE_LOOKUPS.fetch_add(1, Ordering::Relaxed);
    table().primary_id(offset) != 0
}

#[inline]
pub(super) fn reading_of(ch: char) -> Option<Reading<'static>> {
    let offset = han_offset(ch)?;
    #[cfg(test)]
    TABLE_LOOKUPS.fetch_add(1, Ordering::Relaxed);
    let table = table();
    let id = table.primary_id(offset);
    let primary = table.syllable(id)?;
    let alternate = table
        .alternate_id(offset as u16)
        .and_then(|alt_id| table.syllable(alt_id));
    Some(Reading { primary, alternate })
}

#[inline]
fn han_offset(ch: char) -> Option<usize> {
    if ch.is_ascii() {
        return None;
    }
    let offset = u32::from(ch).checked_sub(RANGE_START)? as usize;
    (offset < RANGE_LEN).then_some(offset)
}

#[cfg(test)]
pub(super) fn reset_table_lookups() {
    TABLE_LOOKUPS.store(0, Ordering::Relaxed);
}

#[cfg(test)]
pub(super) fn table_lookups() -> usize {
    TABLE_LOOKUPS.load(Ordering::Relaxed)
}

fn table() -> &'static Table {
    static TABLE: OnceLock<Table> = OnceLock::new();
    TABLE.get_or_init(|| {
        parse_table(include_bytes!("../pinyin.bin")).unwrap_or(Table {
            syllables: Vec::new(),
            primary: &[],
            extras: &[],
            extra_count: 0,
        })
    })
}

#[cfg(test)]
pub(super) fn parse_table_checked(bytes: &'static [u8]) -> Result<(), &'static str> {
    parse_table(bytes).map(|_| ())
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
    let mut cursor: usize = 12;
    let blob_end = cursor.saturating_add(blob_len);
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
    let extra_bytes = extra_count.saturating_mul(4);
    if cursor.saturating_add(extra_bytes) != bytes.len() {
        return Err("truncated alternate readings");
    }
    let extras = &bytes[cursor..cursor + extra_bytes];
    let mut previous = 0_u16;
    for index in 0..extra_count {
        let base = index * 4;
        let offset = u16::from_le_bytes([extras[base], extras[base + 1]]);
        let syllable_id = u16::from_le_bytes([extras[base + 2], extras[base + 3]]);
        if index > 0 && offset < previous {
            return Err("alternate readings are not sorted");
        }
        if usize::from(offset) >= RANGE_LEN
            || syllable_id == 0
            || usize::from(syllable_id) >= syllables.len()
        {
            return Err("bad alternate reading");
        }
        previous = offset;
    }
    Ok(Table {
        syllables,
        primary,
        extras,
        extra_count,
    })
}

impl Table {
    #[inline]
    fn primary_id(&self, offset: usize) -> u16 {
        let idx = offset.saturating_mul(2);
        let Some(pair) = self.primary.get(idx..idx + 2) else {
            return 0;
        };
        u16::from_le_bytes([pair[0], pair[1]])
    }

    #[inline]
    fn alternate_id(&self, target_offset: u16) -> Option<u16> {
        let mut low = 0_usize;
        let mut high = self.extra_count;
        while low < high {
            let mid = low + (high - low) / 2;
            let base = mid * 4;
            let offset = u16::from_le_bytes([self.extras[base], self.extras[base + 1]]);
            match offset.cmp(&target_offset) {
                std::cmp::Ordering::Less => low = mid + 1,
                std::cmp::Ordering::Greater => high = mid,
                std::cmp::Ordering::Equal => {
                    return Some(u16::from_le_bytes([
                        self.extras[base + 2],
                        self.extras[base + 3],
                    ]));
                }
            }
        }
        None
    }

    #[inline]
    fn syllable(&self, id: u16) -> Option<&'static str> {
        self.syllables
            .get(usize::from(id))
            .copied()
            .filter(|syllable| !syllable.is_empty())
    }
}
