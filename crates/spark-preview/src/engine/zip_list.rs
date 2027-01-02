use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use super::fs_guard::open_regular_file;
pub(super) use super::zip_item::{
    MAX_ZIP_NAME_BYTES, ZipEntryKind, ZipItem, add_parents, decode_zip_name, u16_at, u32_at,
    upsert_item, zip_has_traversal, zip_is_symlink, zip_item, zip64_sizes,
};
use super::*;

pub(super) struct ZipListing {
    pub(super) entries: Vec<PreviewDirEntry>,
    pub(super) uncompressed: u64,
    pub(super) compressed: u64,
    pub(super) entry_count_capped: bool,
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
    let (mut file, meta) = open_regular_file(path).map_err(|_| ())?;
    let file_len = meta.len();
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
    let mut path_index: HashMap<String, usize> = HashMap::new();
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
            .and_then(|v| v.checked_add(extra_len))
            .and_then(|v| v.checked_add(comment_len))
            .ok_or(())?;
        let next = cursor.checked_add(total).ok_or(())?;
        if next > central.len() {
            return Err(());
        }
        let name_bytes = &central[cursor + 46..cursor + 46 + name_len];
        let extra = &central[cursor + 46 + name_len..cursor + 46 + name_len + extra_len];
        let (size, compressed_size, _) =
            zip64_sizes(extra, uncompressed, compressed, local_offset)?;
        let raw_name = decode_zip_name(
            &name_bytes[..name_bytes.len().min(MAX_ZIP_NAME_BYTES)],
            flags,
        );
        if let Some(item) = zip_item(
            &raw_name,
            name_bytes.len() > MAX_ZIP_NAME_BYTES,
            method_host,
            external,
            size,
            compressed_size,
        ) {
            if matches!(item.kind, ZipEntryKind::File | ZipEntryKind::Directory) {
                add_parents(
                    &mut items,
                    &mut path_index,
                    &item.path,
                    &mut entry_count_capped,
                );
            }
            upsert_item(&mut items, &mut path_index, item, &mut entry_count_capped);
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
        let left_dir = left.kind == ZipEntryKind::Directory;
        let right_dir = right.kind == ZipEntryKind::Directory;
        right_dir.cmp(&left_dir).then_with(|| {
            left.name
                .to_lowercase()
                .cmp(&right.name.to_lowercase())
                .then_with(|| left.path.to_lowercase().cmp(&right.path.to_lowercase()))
        })
    });
    let mut uncompressed_total = 0u64;
    let mut compressed_total = 0u64;
    for item in &items {
        if item.kind == ZipEntryKind::Directory {
            continue;
        }
        uncompressed_total = uncompressed_total.saturating_add(item.size);
        compressed_total = compressed_total.saturating_add(item.compressed);
    }
    let entries = items
        .into_iter()
        .map(|item| {
            let is_dir = item.kind == ZipEntryKind::Directory;
            let meta = match item.kind {
                ZipEntryKind::Directory => "Folder".to_string(),
                ZipEntryKind::Symlink => "Symlink".to_string(),
                ZipEntryKind::UnsafePath => "Unsafe path".to_string(),
                ZipEntryKind::File => format_byte_size(item.size),
            };
            PreviewDirEntry {
                name: item.name,
                path: item.path,
                is_dir,
                meta,
            }
        })
        .collect();
    Ok(ZipListing {
        entries,
        uncompressed: uncompressed_total,
        compressed: compressed_total,
        entry_count_capped,
    })
}
