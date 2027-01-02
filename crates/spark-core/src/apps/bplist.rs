use std::fs::File;
use std::io::Read;
use std::path::Path;

pub(super) const MAX_PLIST_BYTES: u64 = 1024 * 1024;
pub(super) const MAX_LOCTABLE_BYTES: u64 = 4 * 1024 * 1024;
const MAX_BPLIST_OBJECTS: usize = 65_536;

/// Reads up to `max_bytes` from a regular file (following symlinks to regular files,
/// rejecting directories, FIFOs, and oversized payloads).
pub(super) fn read_capped_regular_file(path: &Path, max_bytes: u64) -> Option<Vec<u8>> {
    let file = File::open(path).ok()?;
    let meta = file.metadata().ok()?;
    if !meta.is_file() || meta.len() > max_bytes {
        return None;
    }
    let cap = usize::try_from(meta.len()).ok()?.min(max_bytes as usize);
    let mut buf = Vec::with_capacity(cap);
    file.take(max_bytes.saturating_add(1))
        .read_to_end(&mut buf)
        .ok()?;
    if (buf.len() as u64) > max_bytes {
        return None;
    }
    Some(buf)
}

/// Zero-fork `bplist00` reader for top-level and nested (`.loctable`) string dictionaries.
pub(super) struct BplistView<'a> {
    bytes: &'a [u8],
    offset_int_size: usize,
    object_ref_size: usize,
    num_objects: usize,
    top_object: usize,
    offset_table_offset: usize,
}

impl<'a> BplistView<'a> {
    pub(super) fn parse(bytes: &'a [u8]) -> Option<Self> {
        if bytes.len() < 40 || !bytes.starts_with(b"bplist00") {
            return None;
        }
        let trailer = &bytes[bytes.len() - 32..];
        let offset_int_size = usize::from(trailer[6]);
        let object_ref_size = usize::from(trailer[7]);
        if !matches!(offset_int_size, 1 | 2 | 4 | 8) || !matches!(object_ref_size, 1 | 2 | 4 | 8) {
            return None;
        }
        let num_objects =
            usize::try_from(u64::from_be_bytes(trailer[8..16].try_into().ok()?)).ok()?;
        let top_object =
            usize::try_from(u64::from_be_bytes(trailer[16..24].try_into().ok()?)).ok()?;
        let offset_table_offset =
            usize::try_from(u64::from_be_bytes(trailer[24..32].try_into().ok()?)).ok()?;
        if num_objects == 0
            || num_objects > MAX_BPLIST_OBJECTS
            || top_object >= num_objects
            || offset_table_offset < 8
        {
            return None;
        }
        let table_bytes = num_objects.checked_mul(offset_int_size)?;
        let table_end = offset_table_offset.checked_add(table_bytes)?;
        if table_end > bytes.len() - 32 {
            return None;
        }
        let view = Self {
            bytes,
            offset_int_size,
            object_ref_size,
            num_objects,
            top_object,
            offset_table_offset,
        };
        // Confirm top_object is a valid dictionary marker (0xD_) so exotic root types fall back.
        let top_off = view.object_offset(top_object)?;
        if (view.bytes.get(top_off)? >> 4) != 0x0D {
            return None;
        }
        Some(view)
    }

    pub(super) fn top_string(&self, key: &str) -> Option<String> {
        self.dict_string(self.top_object, key)
    }

    pub(super) fn nested_dict_string(&self, outer_key: &str, inner_key: &str) -> Option<String> {
        let sub_ref = self.dict_value_ref(self.top_object, outer_key)?;
        self.dict_string(sub_ref, inner_key)
    }

    fn dict_string(&self, dict_obj: usize, target_key: &str) -> Option<String> {
        let val_ref = self.dict_value_ref(dict_obj, target_key)?;
        let value = self.decode_string(val_ref)?;
        let trimmed = value.trim();
        (!trimmed.is_empty()).then(|| trimmed.to_string())
    }

    fn dict_value_ref(&self, dict_obj: usize, target_key: &str) -> Option<usize> {
        let off = self.object_offset(dict_obj)?;
        let marker = *self.bytes.get(off)?;
        if (marker >> 4) != 0x0D {
            return None;
        }
        let (count, refs_start) = self.read_count(off + 1, marker & 0x0F)?;
        if count > self.num_objects {
            return None;
        }
        let span = count.checked_mul(self.object_ref_size)?;
        let keys_end = refs_start.checked_add(span)?;
        let vals_end = keys_end.checked_add(span)?;
        let keys = self.bytes.get(refs_start..keys_end)?;
        let vals = self.bytes.get(keys_end..vals_end)?;
        for idx in 0..count {
            let slot = idx * self.object_ref_size;
            let key_ref = read_be_uint(&keys[slot..slot + self.object_ref_size])?;
            if self.string_equals(key_ref, target_key) {
                return read_be_uint(&vals[slot..slot + self.object_ref_size]);
            }
        }
        None
    }

    fn string_equals(&self, obj_idx: usize, expected: &str) -> bool {
        let Some(off) = self.object_offset(obj_idx) else {
            return false;
        };
        let Some(&marker) = self.bytes.get(off) else {
            return false;
        };
        let kind = marker >> 4;
        if matches!(kind, 0x05 | 0x07) {
            let Some((len, start)) = self.read_count(off + 1, marker & 0x0F) else {
                return false;
            };
            let Some(end) = start.checked_add(len) else {
                return false;
            };
            let Some(raw) = self.bytes.get(start..end) else {
                return false;
            };
            let trimmed = raw.strip_suffix(&[0]).unwrap_or(raw);
            return trimmed == expected.as_bytes();
        }
        self.decode_string(obj_idx)
            .is_some_and(|decoded| decoded == expected)
    }

    fn decode_string(&self, obj_idx: usize) -> Option<String> {
        let off = self.object_offset(obj_idx)?;
        let marker = *self.bytes.get(off)?;
        let (count, start) = self.read_count(off + 1, marker & 0x0F)?;
        match marker >> 4 {
            0x05 | 0x07 => {
                let end = start.checked_add(count)?;
                let raw = self.bytes.get(start..end)?;
                let trimmed = raw.strip_suffix(&[0]).unwrap_or(raw);
                std::str::from_utf8(trimmed).ok().map(ToOwned::to_owned)
            }
            0x06 => {
                let byte_len = count.checked_mul(2)?;
                let end = start.checked_add(byte_len)?;
                let raw = self.bytes.get(start..end)?;
                let units: Vec<u16> = raw
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|pair| u16::from_be_bytes(*pair))
                    .collect();
                String::from_utf16(&units).ok()
            }
            _ => None,
        }
    }

    fn object_offset(&self, obj_idx: usize) -> Option<usize> {
        if obj_idx >= self.num_objects {
            return None;
        }
        let slot = self
            .offset_table_offset
            .checked_add(obj_idx.checked_mul(self.offset_int_size)?)?;
        let slice = self.bytes.get(slot..slot + self.offset_int_size)?;
        let off = read_be_uint(slice)?;
        (off >= 8 && off < self.offset_table_offset).then_some(off)
    }

    fn read_count(&self, pos: usize, low_nibble: u8) -> Option<(usize, usize)> {
        if low_nibble != 0x0F {
            return Some((usize::from(low_nibble), pos));
        }
        let int_marker = *self.bytes.get(pos)?;
        if (int_marker >> 4) != 0x01 {
            return None;
        }
        let pow = int_marker & 0x0F;
        if pow > 3 {
            return None;
        }
        let width = 1_usize << pow;
        let start = pos.checked_add(1)?;
        let end = start.checked_add(width)?;
        let value = read_be_uint(self.bytes.get(start..end)?)?;
        Some((value, end))
    }
}

fn read_be_uint(slice: &[u8]) -> Option<usize> {
    match slice.len() {
        1 => Some(usize::from(slice[0])),
        2 => Some(usize::from(u16::from_be_bytes([slice[0], slice[1]]))),
        4 => usize::try_from(u32::from_be_bytes(slice.try_into().ok()?)).ok(),
        8 => usize::try_from(u64::from_be_bytes(slice.try_into().ok()?)).ok(),
        _ => None,
    }
}
