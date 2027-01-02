use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use super::fs_guard::open_regular_file;
use super::zip_list::{zip_has_traversal, zip_is_symlink};
use super::*;

pub(super) fn preview_office(
    path: &Path,
    display_path: String,
    name: String,
    total_bytes: u64,
) -> Option<FilePreview> {
    let ext = extension(path);
    if total_bytes > MAX_OFFICE_ARCHIVE_BYTES {
        return Some(office_blocked(
            display_path,
            name,
            &ext,
            total_bytes,
            "too large for inline preview",
        ));
    }
    #[cfg(target_os = "macos")]
    if let Some(preview) =
        preview_quicklook(path, display_path.clone(), name.clone(), total_bytes, false)
    {
        return Some(preview);
    }
    match extract_office_markdown(path, &ext) {
        Ok((markdown, truncated)) => Some(FilePreview {
            path: display_path,
            name,
            kind: "markdown".to_string(),
            language: "markdown".to_string(),
            summary: format!("{} · {}", office_noun(&ext), format_byte_size(total_bytes)),
            markdown,
            truncated,
            ..FilePreview::default()
        }),
        Err(OfficeFault::Unsafe) => Some(office_blocked(
            display_path,
            name,
            &ext,
            total_bytes,
            "preview blocked (compression limit)",
        )),
        Err(OfficeFault::Invalid) => None,
    }
}

pub(super) fn office_noun(ext: &str) -> String {
    let label = match ext {
        "docx" => "DOCX",
        "pptx" => "PPTX",
        "xlsx" => "XLSX",
        "odt" => "ODT",
        "epub" => "EPUB",
        _ => "Office",
    };
    let kind = if ext == "epub" { "book" } else { "document" };
    format!("{label} {kind}")
}

pub(super) fn office_blocked(
    display_path: String,
    name: String,
    ext: &str,
    total_bytes: u64,
    reason: &str,
) -> FilePreview {
    FilePreview {
        path: display_path,
        name,
        kind: "binary".to_string(),
        language: ext.to_string(),
        summary: format!(
            "{} · {reason} · {}",
            office_noun(ext),
            format_byte_size(total_bytes)
        ),
        ..FilePreview::default()
    }
}

#[derive(Debug)]
pub(super) enum OfficeFault {
    Unsafe,
    Invalid,
}

pub(super) fn extract_office_markdown(
    path: &Path,
    ext: &str,
) -> Result<(String, bool), OfficeFault> {
    let (_, meta) = open_regular_file(path).map_err(|_| OfficeFault::Invalid)?;
    if meta.len() > MAX_OFFICE_ARCHIVE_BYTES {
        return Err(OfficeFault::Unsafe);
    }
    let central = read_central_directory(path).map_err(|_| OfficeFault::Invalid)?;
    let records = scan_zip_records(&central.bytes, MAX_OFFICE_ENTRIES)?;
    let mut budget = 0u64;
    let markdown = match ext {
        "docx" => docx_markdown(path, &records, &mut budget)?,
        "pptx" => pptx_markdown(path, &records, &mut budget)?,
        "xlsx" => xlsx_markdown(path, &records, &mut budget)?,
        "odt" => odt_markdown(path, &records, &mut budget)?,
        "epub" => epub_markdown(path, &records, &mut budget)?,
        _ => return Err(OfficeFault::Invalid),
    };
    Ok(bound_text(&markdown, MAX_OFFICE_MARKDOWN))
}

pub(super) struct ZipRecord {
    pub(super) name: String,
    pub(super) version_made: u16,
    pub(super) external: u32,
    pub(super) method: u16,
    pub(super) flags: u16,
    pub(super) compressed: u64,
    pub(super) uncompressed: u64,
    pub(super) local_offset: u64,
}

pub(super) fn scan_zip_records(
    central: &[u8],
    max_entries: usize,
) -> Result<Vec<ZipRecord>, OfficeFault> {
    let mut records = Vec::new();
    let mut cursor = 0usize;
    while cursor + 46 <= central.len() && records.len() < max_entries {
        if central[cursor..cursor + 4] != [0x50, 0x4b, 0x01, 0x02] {
            break;
        }
        let version_made = u16_at(central, cursor + 4);
        let flags = u16_at(central, cursor + 8);
        let method = u16_at(central, cursor + 10);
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
            .ok_or(OfficeFault::Invalid)?;
        let next = cursor.checked_add(total).ok_or(OfficeFault::Invalid)?;
        if next > central.len() {
            return Err(OfficeFault::Invalid);
        }
        if name_len > MAX_ZIP_NAME_BYTES {
            return Err(OfficeFault::Unsafe);
        }
        let name_bytes = &central[cursor + 46..cursor + 46 + name_len];
        let extra = &central[cursor + 46 + name_len..cursor + 46 + name_len + extra_len];
        let (uncompressed, compressed, local_offset) =
            zip64_sizes(extra, uncompressed, compressed, local_offset)
                .map_err(|_| OfficeFault::Invalid)?;
        records.push(ZipRecord {
            name: decode_zip_name(name_bytes, flags),
            version_made,
            external,
            method,
            flags,
            compressed,
            uncompressed,
            local_offset,
        });
        cursor = next;
    }
    if records.is_empty() {
        Err(OfficeFault::Invalid)
    } else {
        Ok(records)
    }
}

pub(super) fn declared_office_bomb(uncompressed: u64, compressed: u64) -> bool {
    if uncompressed <= MAX_OFFICE_XML_ENTRY_BYTES {
        return false;
    }
    compressed == 0 || uncompressed / compressed.max(1) > ZIP_BOMB_RATIO
}

pub(super) fn read_named_record(
    path: &Path,
    records: &[ZipRecord],
    name: &str,
    budget: &mut u64,
) -> Result<Vec<u8>, OfficeFault> {
    let record = find_record(records, name).ok_or(OfficeFault::Invalid)?;
    read_zip_record(path, record, budget)
}

pub(super) fn find_record<'a>(records: &'a [ZipRecord], name: &str) -> Option<&'a ZipRecord> {
    let want = zip_name_key(name);
    records
        .iter()
        .find(|record| zip_name_key(&record.name) == want)
}

pub(super) fn zip_name_key(name: &str) -> String {
    name.replace('\\', "/")
        .trim_start_matches("./")
        .trim_start_matches('/')
        .to_string()
}

pub(super) fn read_zip_record(
    path: &Path,
    record: &ZipRecord,
    budget: &mut u64,
) -> Result<Vec<u8>, OfficeFault> {
    if zip_is_symlink(record.version_made, record.external) || zip_has_traversal(&record.name) {
        return Err(OfficeFault::Unsafe);
    }
    if record.flags & 1 != 0 || (record.method != 0 && record.method != 8) {
        return Err(OfficeFault::Invalid);
    }
    if declared_office_bomb(record.uncompressed, record.compressed) {
        return Err(OfficeFault::Unsafe);
    }
    let (mut file, _) = open_regular_file(path).map_err(|_| OfficeFault::Invalid)?;
    file.seek(SeekFrom::Start(record.local_offset))
        .map_err(|_| OfficeFault::Invalid)?;
    let mut header = [0u8; 30];
    file.read_exact(&mut header)
        .map_err(|_| OfficeFault::Invalid)?;
    if header[..4] != [0x50, 0x4b, 0x03, 0x04] {
        return Err(OfficeFault::Invalid);
    }
    let name_len = u64::from(u16::from_le_bytes([header[26], header[27]]));
    let extra_len = u64::from(u16::from_le_bytes([header[28], header[29]]));
    file.seek(SeekFrom::Current(
        i64::try_from(name_len.saturating_add(extra_len)).map_err(|_| OfficeFault::Invalid)?,
    ))
    .map_err(|_| OfficeFault::Invalid)?;
    let claimed = record.compressed;
    let input_len = if claimed == 0 {
        0
    } else {
        claimed.min(MAX_OFFICE_XML_ENTRY_BYTES)
    };
    let data = if record.method == 0 {
        read_capped_bytes((&mut file).take(input_len), MAX_OFFICE_XML_ENTRY_BYTES)?
    } else if input_len == 0 {
        Vec::new()
    } else {
        let decoder = flate2::read::DeflateDecoder::new((&mut file).take(input_len));
        read_capped_bytes(decoder, MAX_OFFICE_XML_ENTRY_BYTES)?
    };
    if claimed > MAX_OFFICE_XML_ENTRY_BYTES {
        return Err(OfficeFault::Unsafe);
    }
    let produced = data.len() as u64;
    if input_len > 0 && produced > 64 * 1024 && produced / input_len > ZIP_BOMB_RATIO {
        return Err(OfficeFault::Unsafe);
    }
    if budget.saturating_add(produced) > MAX_OFFICE_TOTAL_DECOMPRESSED {
        return Err(OfficeFault::Unsafe);
    }
    *budget += produced;
    Ok(data)
}

pub(super) fn read_capped_bytes<R: Read>(reader: R, cap: u64) -> Result<Vec<u8>, OfficeFault> {
    let mut limited = reader.take(cap.saturating_add(1));
    let mut output = Vec::new();
    if limited.read_to_end(&mut output).is_err() {
        if output.len() as u64 > cap {
            return Err(OfficeFault::Unsafe);
        }
        return Err(OfficeFault::Invalid);
    }
    if output.len() as u64 > cap {
        Err(OfficeFault::Unsafe)
    } else {
        Ok(output)
    }
}

pub(super) fn xml_lossy(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}
