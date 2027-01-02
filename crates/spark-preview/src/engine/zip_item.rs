//! ZIP entry classification, traversal/symlink detection, bounded parent synthesis, and Zip64 helpers.

use std::collections::HashMap;

pub(crate) const MAX_ZIP_NAME_BYTES: usize = 1024;
pub(crate) const MAX_ZIP_PATH_DEPTH: usize = 64;
pub(crate) const MAX_SYNTHESIZED_ZIP_ITEMS: usize = 4_096;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ZipEntryKind {
    File,
    Directory,
    Symlink,
    UnsafePath,
}

pub(super) struct ZipItem {
    pub(super) name: String,
    pub(super) path: String,
    pub(super) kind: ZipEntryKind,
    pub(super) size: u64,
    pub(super) compressed: u64,
}

pub(super) fn zip_item(
    raw_name: &str,
    name_truncated: bool,
    version_made: u16,
    external: u32,
    size: u64,
    compressed: u64,
) -> Option<ZipItem> {
    let normalized = raw_name.replace('\\', "/");
    let path = normalized.trim_end_matches('/').to_string();
    if path.is_empty() || path.contains('\0') {
        return None;
    }
    let depth = path.split('/').filter(|seg| !seg.is_empty()).count();
    let kind = if name_truncated || depth > MAX_ZIP_PATH_DEPTH || zip_has_traversal(raw_name) {
        ZipEntryKind::UnsafePath
    } else if zip_is_symlink(version_made, external) {
        ZipEntryKind::Symlink
    } else if zip_is_dir(raw_name, version_made, external) {
        ZipEntryKind::Directory
    } else {
        ZipEntryKind::File
    };
    let name = path.rsplit('/').next().unwrap_or(path.as_str()).to_string();
    let is_dir = kind == ZipEntryKind::Directory;
    let safe_file = kind == ZipEntryKind::File;
    Some(ZipItem {
        name,
        path,
        kind,
        size: if safe_file { size } else { 0 },
        compressed: if is_dir { 0 } else { compressed },
    })
}

pub(super) fn zip_is_symlink(version_made: u16, external: u32) -> bool {
    (version_made >> 8) == 3 && ((external >> 16) & 0o170000) == 0o120000
}

pub(super) fn zip_has_traversal(raw_name: &str) -> bool {
    if raw_name.starts_with('/') || raw_name.starts_with('\\') {
        return true;
    }
    let bytes = raw_name.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        return true;
    }
    raw_name.split(['/', '\\']).any(|segment| segment == "..")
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

pub(super) fn add_parents(
    items: &mut Vec<ZipItem>,
    path_index: &mut HashMap<String, usize>,
    path: &str,
    capped: &mut bool,
) {
    let mut rest = path;
    let mut hops = 0usize;
    while let Some((parent, _)) = rest.rsplit_once('/') {
        if parent.is_empty() || hops >= MAX_ZIP_PATH_DEPTH {
            break;
        }
        hops += 1;
        if let Some(&existing_idx) = path_index.get(parent)
            && items[existing_idx].kind == ZipEntryKind::Directory
        {
            break;
        }
        let name = parent.rsplit('/').next().unwrap_or(parent).to_string();
        let folder = ZipItem {
            name,
            path: parent.to_string(),
            kind: ZipEntryKind::Directory,
            size: 0,
            compressed: 0,
        };
        upsert_item(items, path_index, folder, capped);
        rest = parent;
    }
}

pub(super) fn upsert_item(
    items: &mut Vec<ZipItem>,
    path_index: &mut HashMap<String, usize>,
    item: ZipItem,
    capped: &mut bool,
) {
    if let Some(&idx) = path_index.get(&item.path) {
        let existing = &mut items[idx];
        if item.kind == ZipEntryKind::Directory {
            existing.kind = ZipEntryKind::Directory;
            existing.size = 0;
            existing.compressed = 0;
            existing.name = item.name;
        } else if existing.kind != ZipEntryKind::Directory {
            existing.kind = item.kind;
            existing.size = item.size;
            existing.compressed = item.compressed;
        }
        return;
    }
    if items.len() >= MAX_SYNTHESIZED_ZIP_ITEMS {
        *capped = true;
        return;
    }
    let idx = items.len();
    path_index.insert(item.path.clone(), idx);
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
        let mut exp_u = u64::from(uncompressed);
        let mut exp_c = u64::from(compressed);
        let mut exp_o = u64::from(offset);
        if uncompressed == u32::MAX {
            if data.len() < cursor + 8 {
                return Err(());
            }
            exp_u = u64::from_le_bytes(data[cursor..cursor + 8].try_into().map_err(|_| ())?);
            cursor += 8;
        }
        if compressed == u32::MAX {
            if data.len() < cursor + 8 {
                return Err(());
            }
            exp_c = u64::from_le_bytes(data[cursor..cursor + 8].try_into().map_err(|_| ())?);
            cursor += 8;
        }
        if offset == u32::MAX {
            if data.len() < cursor + 8 {
                return Err(());
            }
            exp_o = u64::from_le_bytes(data[cursor..cursor + 8].try_into().map_err(|_| ())?);
        }
        return Ok((exp_u, exp_c, exp_o));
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
