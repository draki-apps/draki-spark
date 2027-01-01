#![allow(unused_imports)]
#[allow(unused_imports)]
use std::fs::File;

use std::io::{Read, Seek, SeekFrom, Write};

use std::path::{Path, PathBuf};

#[cfg(not(target_os = "macos"))]
use std::process::{Command, Stdio};

#[cfg(not(target_os = "macos"))]
use std::time::Instant;

use std::time::{Duration, UNIX_EPOCH};

use ab_glyph::{Font, ScaleFont};

use crate::model::{FilePreview, PreviewDirEntry};

#[allow(unused_imports)]
use super::*;

pub(super) struct ZipListing {
    pub(super) entries: Vec<PreviewDirEntry>,
    pub(super) uncompressed: u64,
    pub(super) compressed: u64,
    pub(super) entry_count_capped: bool,
}

pub(super) struct ZipItem {
    pub(super) name: String,
    pub(super) path: String,
    pub(super) is_dir: bool,
    pub(super) size: u64,
    pub(super) compressed: u64,
}

pub(super) struct CentralDirectory {
    pub(super) bytes: Vec<u8>,
    pub(super) expected_entries: u64,
}

pub(super) fn read_zip_listing(path: &Path) -> Result<ZipListing, ()> {
    let central = read_central_directory(path)?;
    parse_central_directory(&central.bytes, central.expected_entries)
}

pub(super) fn read_central_directory(path: &Path) -> Result<CentralDirectory, ()> {
    let mut file = File::open(path).map_err(|_| ())?;
    let file_len = file.metadata().map_err(|_| ())?.len();
    if file_len < 22 {
        return Err(());
    }
    let window = EOCD_SCAN.min(file_len);
    let tail_start = file_len - window;
    file.seek(SeekFrom::Start(tail_start)).map_err(|_| ())?;
    let mut tail = vec![0_u8; window as usize];
    file.read_exact(&mut tail).map_err(|_| ())?;
    let eocd = find_eocd(&tail).ok_or(())?;
    let mut entries = u64::from(u16_at(&tail, eocd + 10));
    let mut cd_size = u64::from(u32_at(&tail, eocd + 12));
    let mut cd_offset = u64::from(u32_at(&tail, eocd + 16));
    if entries == 0xffff || cd_size == 0xffff_ffff || cd_offset == 0xffff_ffff {
        let eocd_abs = tail_start + eocd as u64;
        if let Some(zip64) = read_zip64(&mut file, eocd_abs)? {
            if entries == 0xffff {
                entries = zip64.0;
            }
            if cd_size == 0xffff_ffff {
                cd_size = zip64.1;
            }
            if cd_offset == 0xffff_ffff {
                cd_offset = zip64.2;
            }
        }
    }
    if cd_size > MAX_CENTRAL_DIRECTORY || cd_offset.saturating_add(cd_size) > file_len {
        return Err(());
    }
    file.seek(SeekFrom::Start(cd_offset)).map_err(|_| ())?;
    let mut bytes = vec![0_u8; cd_size as usize];
    file.read_exact(&mut bytes).map_err(|_| ())?;
    Ok(CentralDirectory {
        bytes,
        expected_entries: entries,
    })
}

pub(super) fn find_eocd(tail: &[u8]) -> Option<usize> {
    if tail.len() < 22 {
        return None;
    }
    let mut index = tail.len() - 22;
    loop {
        if tail[index..index + 4] == [0x50, 0x4b, 0x05, 0x06] {
            let comment = usize::from(u16_at(tail, index + 20));
            if index + 22 + comment == tail.len() {
                return Some(index);
            }
        }
        if index == 0 {
            break;
        }
        index -= 1;
    }
    None
}

pub(super) fn read_zip64(file: &mut File, eocd_abs: u64) -> Result<Option<(u64, u64, u64)>, ()> {
    if eocd_abs < 20 {
        return Ok(None);
    }
    let mut locator = [0_u8; 20];
    file.seek(SeekFrom::Start(eocd_abs - 20)).map_err(|_| ())?;
    file.read_exact(&mut locator).map_err(|_| ())?;
    if locator[..4] != [0x50, 0x4b, 0x06, 0x07] {
        return Ok(None);
    }
    let offset = u64::from_le_bytes(locator[8..16].try_into().map_err(|_| ())?);
    let mut header = [0_u8; 56];
    file.seek(SeekFrom::Start(offset)).map_err(|_| ())?;
    file.read_exact(&mut header).map_err(|_| ())?;
    if header[..4] != [0x50, 0x4b, 0x06, 0x06] {
        return Err(());
    }
    let entries = u64::from_le_bytes(header[32..40].try_into().map_err(|_| ())?);
    let cd_size = u64::from_le_bytes(header[40..48].try_into().map_err(|_| ())?);
    let cd_offset = u64::from_le_bytes(header[48..56].try_into().map_err(|_| ())?);
    Ok(Some((entries, cd_size, cd_offset)))
}

pub(super) fn parse_central_directory(central: &[u8], expected: u64) -> Result<ZipListing, ()> {
    let mut cursor = 0usize;
    let mut items: Vec<ZipItem> = Vec::new();
    let mut parsed = 0u64;
    let mut entry_count_capped = false;
    while cursor + 46 <= central.len() {
        if central[cursor..cursor + 4] != [0x50, 0x4b, 0x01, 0x02] {
            return Err(());
        }
        let flags = u16_at(central, cursor + 8);
        if flags & 1 != 0 {
            return Err(());
        }
        let method_host = u16_at(central, cursor + 4);
        let compressed = u32_at(central, cursor + 20);
        let uncompressed = u32_at(central, cursor + 24);
        let name_len = usize::from(u16_at(central, cursor + 28));
        let extra_len = usize::from(u16_at(central, cursor + 30));
        let comment_len = usize::from(u16_at(central, cursor + 32));
        let external = u32_at(central, cursor + 38);
        let local_offset = u32_at(central, cursor + 42);
        let total = 46usize
            .checked_add(name_len)
            .and_then(|value| value.checked_add(extra_len))
            .and_then(|value| value.checked_add(comment_len))
            .ok_or(())?;
        let next = cursor.checked_add(total).ok_or(())?;
        if next > central.len() {
            return Err(());
        }
        let name_bytes = &central[cursor + 46..cursor + 46 + name_len];
        let extra = &central[cursor + 46 + name_len..cursor + 46 + name_len + extra_len];
        let (size, compressed_size, _) =
            zip64_sizes(extra, uncompressed, compressed, local_offset)?;
        let raw_name = decode_zip_name(name_bytes, flags);
        if let Some(item) = zip_item(&raw_name, method_host, external, size, compressed_size) {
            add_parents(&mut items, &item.path);
            upsert_item(&mut items, item);
        }
        parsed += 1;
        cursor = next;
        if parsed >= MAX_PARSED_ZIP_ENTRIES as u64 {
            if cursor < central.len() {
                entry_count_capped = true;
            }
            break;
        }
    }
    if !entry_count_capped
        && (cursor != central.len() || (expected > 0 && parsed != expected && expected != 0xffff))
    {
        return Err(());
    }
    items.sort_by(|left, right| {
        right.is_dir.cmp(&left.is_dir).then_with(|| {
            left.name
                .to_lowercase()
                .cmp(&right.name.to_lowercase())
                .then_with(|| left.path.to_lowercase().cmp(&right.path.to_lowercase()))
        })
    });
    let mut uncompressed_total = 0u64;
    let mut compressed_total = 0u64;
    for item in &items {
        if item.is_dir {
            continue;
        }
        uncompressed_total = uncompressed_total.saturating_add(item.size);
        compressed_total = compressed_total.saturating_add(item.compressed);
    }
    let entries = items
        .into_iter()
        .map(|item| PreviewDirEntry {
            name: item.name,
            path: item.path,
            is_dir: item.is_dir,
            meta: if item.is_dir {
                "Folder".to_string()
            } else {
                format_byte_size(item.size)
            },
        })
        .collect();
    Ok(ZipListing {
        entries,
        uncompressed: uncompressed_total,
        compressed: compressed_total,
        entry_count_capped,
    })
}

pub(super) fn zip_item(
    raw_name: &str,
    version_made: u16,
    external: u32,
    size: u64,
    compressed: u64,
) -> Option<ZipItem> {
    let is_dir = zip_is_dir(raw_name, version_made, external);
    let path = raw_name.trim_end_matches(['/', '\\']).to_string();
    if path.is_empty() || path.contains('\0') {
        return None;
    }
    let name = path
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(path.as_str())
        .to_string();
    Some(ZipItem {
        name,
        path,
        is_dir,
        size: if is_dir { 0 } else { size },
        compressed: if is_dir { 0 } else { compressed },
    })
}

pub(super) fn zip_is_dir(name: &str, version_made: u16, external: u32) -> bool {
    if name.ends_with('/') || name.ends_with('\\') {
        return true;
    }
    let host = version_made >> 8;
    if host == 3 {
        let mode = external >> 16;
        return mode & 0o170000 == 0o040000;
    }
    external & 0x10 != 0
}

pub(super) fn add_parents(items: &mut Vec<ZipItem>, path: &str) {
    let mut rest = path;
    while let Some((parent, _)) = rest.rsplit_once('/') {
        if parent.is_empty() {
            break;
        }
        if let Some(item) = zip_item(&format!("{parent}/"), 0, 0x10, 0, 0) {
            upsert_item(items, item);
        }
        rest = parent;
    }
}

pub(super) fn upsert_item(items: &mut Vec<ZipItem>, item: ZipItem) {
    if let Some(existing) = items.iter_mut().find(|entry| entry.path == item.path) {
        if item.is_dir {
            existing.is_dir = true;
            existing.size = 0;
            existing.compressed = 0;
            existing.name = item.name;
        } else if !existing.is_dir {
            existing.size = item.size;
            existing.compressed = item.compressed;
        }
        return;
    }
    items.push(item);
}

pub(super) fn zip64_sizes(
    extra: &[u8],
    uncompressed: u32,
    compressed: u32,
    offset: u32,
) -> Result<(u64, u64, u64), ()> {
    if uncompressed != u32::MAX && compressed != u32::MAX && offset != u32::MAX {
        return Ok((
            u64::from(uncompressed),
            u64::from(compressed),
            u64::from(offset),
        ));
    }
    let mut index = 0usize;
    while index + 4 <= extra.len() {
        let id = u16_at(extra, index);
        let size = usize::from(u16_at(extra, index + 2));
        index += 4;
        if index + size > extra.len() {
            return Err(());
        }
        let data = &extra[index..index + size];
        index += size;
        if id != 0x0001 {
            continue;
        }
        let mut cursor = 0usize;
        let mut expanded_uncompressed = u64::from(uncompressed);
        let mut expanded_compressed = u64::from(compressed);
        let mut expanded_offset = u64::from(offset);
        if uncompressed == u32::MAX {
            if data.len() < cursor + 8 {
                return Err(());
            }
            expanded_uncompressed =
                u64::from_le_bytes(data[cursor..cursor + 8].try_into().map_err(|_| ())?);
            cursor += 8;
        }
        if compressed == u32::MAX {
            if data.len() < cursor + 8 {
                return Err(());
            }
            expanded_compressed =
                u64::from_le_bytes(data[cursor..cursor + 8].try_into().map_err(|_| ())?);
            cursor += 8;
        }
        if offset == u32::MAX {
            if data.len() < cursor + 8 {
                return Err(());
            }
            expanded_offset =
                u64::from_le_bytes(data[cursor..cursor + 8].try_into().map_err(|_| ())?);
        }
        return Ok((expanded_uncompressed, expanded_compressed, expanded_offset));
    }
    Err(())
}

pub(super) fn decode_zip_name(bytes: &[u8], flags: u16) -> String {
    if flags & 0x800 != 0 || std::str::from_utf8(bytes).is_ok() {
        String::from_utf8_lossy(bytes).into_owned()
    } else {
        bytes.iter().map(|byte| char::from(*byte)).collect()
    }
}

pub(super) fn u16_at(bytes: &[u8], index: usize) -> u16 {
    u16::from_le_bytes([bytes[index], bytes[index + 1]])
}

pub(super) fn u32_at(bytes: &[u8], index: usize) -> u32 {
    u32::from_le_bytes([
        bytes[index],
        bytes[index + 1],
        bytes[index + 2],
        bytes[index + 3],
    ])
}
