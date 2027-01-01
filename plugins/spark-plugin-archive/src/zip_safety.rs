//! ZIP central-directory inspection. Payloads are never inflated.

use super::zip_bytes::{ByteSource, corrupt_offsets, malformed, read_u16, read_u32, read_u64};
use super::zip_locate::{locate_central_directory, read_central_directory};

pub const MAX_CENTRAL_DIR_BYTES: u64 = 16 * 1024 * 1024;
pub const MAX_EXTRACT_ENTRIES: usize = 50_000;
pub const MAX_EXTRACT_UNCOMPRESSED_BYTES: u64 = 2 * 1024 * 1024 * 1024;
const SUSPICIOUS_RATIO_THRESHOLD: u64 = 100;
const SUSPICIOUS_UNCOMPRESSED_FLOOR: u64 = 64 * 1024 * 1024;
const ZIP_LOCAL_HEADER_MIN: u64 = 30;
#[allow(dead_code)]
const EOCD_SIGNATURE: u32 = 0x0605_4b50;
#[allow(dead_code)]
const ZIP64_EOCD_SIGNATURE: u32 = 0x0606_4b50;
#[allow(dead_code)]
const ZIP64_LOCATOR_SIGNATURE: u32 = 0x0706_4b50;
#[allow(dead_code)]
const CENTRAL_DIRECTORY_SIGNATURE: u32 = 0x0201_4b50;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ZipSafetyReport {
    pub entry_count: usize,
    pub total_compressed: u64,
    pub total_uncompressed: u64,
}

struct CentralEntry {
    compressed: u64,
    uncompressed: u64,
    local_offset: u64,
}

pub fn inspect_zip(source: &dyn ByteSource) -> Result<ZipSafetyReport, String> {
    let file_len = source.len();
    let location = locate_central_directory(source, file_len)?;
    if location.entry_count > MAX_EXTRACT_ENTRIES as u64 {
        return Err("Refused to extract archive: entry count exceeds 50000 safety limit".into());
    }
    if location.cd_size > MAX_CENTRAL_DIR_BYTES {
        return Err(
            "Refused to extract archive: central directory exceeds 16 MiB safety limit".into(),
        );
    }
    let directory = read_central_directory(source, file_len, &location)?;
    let entries = parse_central_directory(&directory, location.entry_count)?;
    let mut total_compressed = 0u64;
    let mut total_uncompressed = 0u64;
    for entry in &entries {
        total_compressed = total_compressed.saturating_add(entry.compressed);
        total_uncompressed = total_uncompressed.saturating_add(entry.uncompressed);
    }
    if total_uncompressed > MAX_EXTRACT_UNCOMPRESSED_BYTES {
        return Err(
            "Refused to extract archive: uncompressed size exceeds 2 GiB safety limit".into(),
        );
    }
    if declared_ratio_is_suspicious(total_uncompressed, total_compressed) {
        let ratio = compression_ratio_label(total_uncompressed, total_compressed);
        return Err(format!(
            "Refused to extract archive: suspected ZIP bomb (compression ratio {ratio})"
        ));
    }
    ensure_local_offsets_safe(&entries, file_len)?;
    Ok(ZipSafetyReport {
        entry_count: entries.len(),
        total_compressed,
        total_uncompressed,
    })
}

pub fn declared_ratio_is_suspicious(uncompressed: u64, compressed: u64) -> bool {
    let over_floor = uncompressed > SUSPICIOUS_UNCOMPRESSED_FLOOR;
    let ratio_too_high = uncompressed > compressed.saturating_mul(SUSPICIOUS_RATIO_THRESHOLD);
    let empty_compressed = compressed == 0 && uncompressed > SUSPICIOUS_UNCOMPRESSED_FLOOR;
    over_floor && (ratio_too_high || empty_compressed)
}

fn compression_ratio_label(uncompressed: u64, compressed: u64) -> String {
    if compressed == 0 {
        return "infinite".to_owned();
    }
    format!("{}:1", uncompressed / compressed)
}

fn parse_central_directory(directory: &[u8], expected: u64) -> Result<Vec<CentralEntry>, String> {
    let mut cursor = 0usize;
    let mut entries = Vec::new();
    while u64::try_from(entries.len()).unwrap_or(u64::MAX) < expected {
        if cursor
            .checked_add(46)
            .is_none_or(|end| end > directory.len())
        {
            return Err(malformed());
        }
        if read_u32(directory, cursor)? != CENTRAL_DIRECTORY_SIGNATURE {
            return Err(malformed());
        }
        let mut compressed = u64::from(read_u32(directory, cursor + 20)?);
        let mut uncompressed = u64::from(read_u32(directory, cursor + 24)?);
        let name_len = usize::from(read_u16(directory, cursor + 28)?);
        let extra_len = usize::from(read_u16(directory, cursor + 30)?);
        let comment_len = usize::from(read_u16(directory, cursor + 32)?);
        let disk_start = read_u16(directory, cursor + 34)?;
        let mut local_offset = u64::from(read_u32(directory, cursor + 42)?);
        let name_end = cursor
            .checked_add(46)
            .and_then(|value| value.checked_add(name_len))
            .ok_or_else(malformed)?;
        let extra_end = name_end.checked_add(extra_len).ok_or_else(malformed)?;
        let entry_end = extra_end.checked_add(comment_len).ok_or_else(malformed)?;
        if entry_end > directory.len() {
            return Err(malformed());
        }
        let version_made_by = read_u16(directory, cursor + 4)?;
        let external_attrs = read_u32(directory, cursor + 38)?;
        if version_made_by >> 8 == 3 {
            let file_type = (external_attrs >> 16) & 0o170000;
            if file_type == 0o120000
                || (file_type != 0 && file_type != 0o100000 && file_type != 0o040000)
            {
                return Err("Refused to extract archive: symlink or special file".into());
            }
        }
        if unsafe_zip_path(&directory[cursor + 46..name_end]) {
            return Err("Refused to extract archive: unsafe path entry (Zip-Slip)".into());
        }
        if compressed == u64::from(u32::MAX)
            || uncompressed == u64::from(u32::MAX)
            || local_offset == u64::from(u32::MAX)
            || disk_start == u16::MAX
        {
            apply_zip64_extra(
                &directory[name_end..extra_end],
                &mut compressed,
                &mut uncompressed,
                &mut local_offset,
                disk_start,
            )?;
        }
        entries.push(CentralEntry {
            compressed,
            uncompressed,
            local_offset,
        });
        if entries.len() > MAX_EXTRACT_ENTRIES {
            return Err(
                "Refused to extract archive: entry count exceeds 50000 safety limit".into(),
            );
        }
        cursor = entry_end;
    }
    if cursor != directory.len() {
        return Err(malformed());
    }
    Ok(entries)
}

fn apply_zip64_extra(
    extra: &[u8],
    compressed: &mut u64,
    uncompressed: &mut u64,
    local_offset: &mut u64,
    disk_start: u16,
) -> Result<(), String> {
    let mut index = 0usize;
    while index + 4 <= extra.len() {
        let id = read_u16(extra, index)?;
        let size = usize::from(read_u16(extra, index + 2)?);
        let data_end = index.checked_add(4 + size).ok_or_else(malformed)?;
        if data_end > extra.len() {
            return Err(malformed());
        }
        if id == 0x0001 {
            let data = &extra[index + 4..data_end];
            let mut pos = 0usize;
            if *uncompressed == u64::from(u32::MAX) {
                *uncompressed = read_u64(data, pos)?;
                pos += 8;
            }
            if *compressed == u64::from(u32::MAX) {
                *compressed = read_u64(data, pos)?;
                pos += 8;
            }
            if *local_offset == u64::from(u32::MAX) {
                *local_offset = read_u64(data, pos)?;
                pos += 8;
            }
            if disk_start == u16::MAX && read_u32(data, pos)? != 0 {
                return Err(malformed());
            }
            return Ok(());
        }
        index = data_end;
    }
    Err(malformed())
}

pub fn unsafe_zip_path(name: &[u8]) -> bool {
    if name.is_empty() || name.contains(&0) {
        return true;
    }
    if name[0] == b'/' || name[0] == b'\\' {
        return true;
    }
    if name.len() >= 2 && name[0].is_ascii_alphabetic() && name[1] == b':' {
        return true;
    }
    let mut start = 0usize;
    for (index, byte) in name.iter().copied().enumerate() {
        if byte == b'/' || byte == b'\\' {
            if &name[start..index] == b".." {
                return true;
            }
            start = index + 1;
        }
    }
    &name[start..] == b".."
}

fn ensure_local_offsets_safe(entries: &[CentralEntry], file_len: u64) -> Result<(), String> {
    let mut spans = Vec::with_capacity(entries.len());
    for entry in entries {
        let end = entry
            .local_offset
            .checked_add(ZIP_LOCAL_HEADER_MIN)
            .and_then(|value| value.checked_add(entry.compressed))
            .ok_or_else(corrupt_offsets)?;
        if entry.local_offset >= file_len || end > file_len {
            return Err(corrupt_offsets());
        }
        spans.push((entry.local_offset, end));
    }
    spans.sort_by_key(|span| (span.0, span.1));
    for pair in spans.windows(2) {
        if pair[1].0 < pair[0].1 {
            return Err(corrupt_offsets());
        }
    }
    Ok(())
}
