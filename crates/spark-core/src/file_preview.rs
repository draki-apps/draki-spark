//! Rich file previews: rasters, PDF pages, Quick Look thumbnails, media, and ZIP listings.
//!
//! macOS rendering uses ImageIO, PDFKit, AVFoundation, and QuickLookThumbnailing through raw
//! Objective-C / CoreFoundation calls. ZIP central directories are parsed in pure Rust.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, UNIX_EPOCH};

use crate::files::{FilePreview, PreviewDirEntry, format_byte_size};

const MAX_ARCHIVE_ENTRIES: usize = 60;
const EOCD_SCAN: u64 = 64 * 1024 + 22;
const MAX_CENTRAL_DIRECTORY: u64 = 32 * 1024 * 1024;
const RENDER_TIMEOUT: Duration = Duration::from_secs(3);

enum RichKind {
    Raster(&'static str),
    Pdf,
    QlImage,
    QlOther,
    Video,
    Audio,
    Zip,
}

pub(crate) fn preview_rich(
    path: &Path,
    display_path: String,
    name: String,
    total_bytes: u64,
    page: u32,
) -> Option<FilePreview> {
    match classify(&extension(path))? {
        RichKind::Raster(label) => {
            Some(preview_raster(path, display_path, name, total_bytes, label))
        }
        RichKind::Pdf => preview_pdf(path, display_path, name, total_bytes, page),
        RichKind::QlImage => preview_quicklook(path, display_path, name, total_bytes, true),
        RichKind::QlOther => preview_quicklook(path, display_path, name, total_bytes, false),
        RichKind::Video => Some(preview_media(path, display_path, name, total_bytes, true)),
        RichKind::Audio => Some(preview_media(path, display_path, name, total_bytes, false)),
        RichKind::Zip => Some(preview_zip(path, display_path, name, total_bytes)),
    }
}

fn extension(path: &Path) -> String {
    path.extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
}

fn classify(ext: &str) -> Option<RichKind> {
    Some(match ext {
        "png" => RichKind::Raster("PNG"),
        "jpg" | "jpeg" => RichKind::Raster("JPEG"),
        "webp" => RichKind::Raster("WEBP"),
        "gif" => RichKind::Raster("GIF"),
        "bmp" => RichKind::Raster("BMP"),
        "pdf" => RichKind::Pdf,
        "heic" | "heif" | "tiff" | "tif" | "avif" | "psd" | "icns" | "svg" => RichKind::QlImage,
        "docx" | "xlsx" | "pptx" | "doc" | "xls" | "ppt" | "pages" | "numbers" | "key" | "rtf"
        | "usdz" | "ttf" | "otf" | "ttc" | "woff" | "woff2" => RichKind::QlOther,
        "mp4" | "mov" | "m4v" | "mkv" | "webm" | "avi" => RichKind::Video,
        "mp3" | "m4a" | "wav" | "flac" | "aac" | "ogg" | "opus" => RichKind::Audio,
        "zip" => RichKind::Zip,
        _ => return None,
    })
}

fn preview_raster(
    path: &Path,
    display_path: String,
    name: String,
    total_bytes: u64,
    label: &str,
) -> FilePreview {
    let (width, height) = image_pixel_size(path).unwrap_or((0, 0));
    FilePreview {
        path: display_path.clone(),
        name,
        kind: "image".to_string(),
        language: extension(path),
        summary: image_summary(label, width, height, total_bytes),
        image_path: display_path,
        width,
        height,
        ..FilePreview::default()
    }
}

fn preview_pdf(
    path: &Path,
    display_path: String,
    name: String,
    total_bytes: u64,
    page: u32,
) -> Option<FilePreview> {
    if let Some(rendered) = platform_pdf(path, page) {
        return Some(pdf_preview(
            display_path,
            name,
            total_bytes,
            rendered.0,
            rendered.1,
            rendered.2,
            rendered.3,
            rendered.4,
        ));
    }
    if page > 1 {
        return None;
    }
    let image = cached_render(path, 1, || platform_quicklook(path))?;
    let (width, height) = png_file_dimensions(&image).unwrap_or((0, 0));
    Some(pdf_preview(
        display_path,
        name,
        total_bytes,
        1,
        0,
        image.to_string_lossy().into_owned(),
        width,
        height,
    ))
}

#[allow(clippy::too_many_arguments)]
fn pdf_preview(
    display_path: String,
    name: String,
    total_bytes: u64,
    page: u32,
    page_count: u32,
    image_path: String,
    width: u32,
    height: u32,
) -> FilePreview {
    let summary = if page_count > 0 {
        format!(
            "PDF document · Page {page} / {page_count} · {}",
            format_byte_size(total_bytes)
        )
    } else {
        format!(
            "PDF document · Page {page} · {}",
            format_byte_size(total_bytes)
        )
    };
    FilePreview {
        path: display_path,
        name,
        kind: "pdf".to_string(),
        language: "pdf".to_string(),
        summary,
        image_path,
        width,
        height,
        page,
        page_count,
        ..FilePreview::default()
    }
}

fn preview_quicklook(
    path: &Path,
    display_path: String,
    name: String,
    total_bytes: u64,
    image_kind: bool,
) -> Option<FilePreview> {
    let ext = extension(path);
    let cached = cached_render(path, 0, || platform_quicklook(path));
    if cached.is_none() && (ext == "svg" || !image_kind) {
        return None;
    }
    let (width, height) = if image_kind {
        image_pixel_size(path)
            .or_else(|| cached.as_ref().and_then(|image| png_file_dimensions(image)))
            .unwrap_or((0, 0))
    } else {
        cached
            .as_ref()
            .and_then(|image| png_file_dimensions(image))
            .unwrap_or((0, 0))
    };
    if cached.is_none() && width == 0 {
        return None;
    }
    let label = ext.to_ascii_uppercase();
    let summary = if image_kind {
        image_summary(&label, width, height, total_bytes)
    } else {
        format!(
            "{label} {} · {}",
            ql_noun(&ext),
            format_byte_size(total_bytes)
        )
    };
    Some(FilePreview {
        path: display_path,
        name,
        kind: if image_kind { "image" } else { "quicklook" }.to_string(),
        language: ext,
        summary,
        image_path: cached
            .map(|image| image.to_string_lossy().into_owned())
            .unwrap_or_default(),
        width,
        height,
        ..FilePreview::default()
    })
}

fn ql_noun(ext: &str) -> &'static str {
    match ext {
        "ttf" | "otf" | "ttc" | "woff" | "woff2" => "font",
        "usdz" => "model",
        _ => "document",
    }
}

fn preview_media(
    path: &Path,
    display_path: String,
    name: String,
    total_bytes: u64,
    video: bool,
) -> FilePreview {
    let (duration_ms, mut width, mut height) = platform_media(path).unwrap_or((0, 0, 0));
    let cached = cached_render(path, 0, || platform_quicklook(path));
    if (width == 0 || height == 0)
        && video
        && let Some(image) = cached.as_ref()
        && let Some(size) = png_file_dimensions(image)
    {
        width = size.0;
        height = size.1;
    }
    let poster_size = cached.as_ref().and_then(|image| png_file_dimensions(image));
    if !video {
        width = poster_size.map(|size| size.0).unwrap_or(0);
        height = poster_size.map(|size| size.1).unwrap_or(0);
    }
    let ext = extension(path);
    let label = ext.to_ascii_uppercase();
    let kind_word = if video { "video" } else { "audio" };
    FilePreview {
        path: display_path,
        name,
        kind: kind_word.to_string(),
        language: ext,
        summary: media_summary(
            &label,
            kind_word,
            duration_ms,
            width,
            height,
            total_bytes,
            video,
        ),
        image_path: cached
            .map(|image| image.to_string_lossy().into_owned())
            .unwrap_or_default(),
        width,
        height,
        duration_ms,
        ..FilePreview::default()
    }
}

fn preview_zip(path: &Path, display_path: String, name: String, total_bytes: u64) -> FilePreview {
    match read_zip_listing(path) {
        Ok(listing) => {
            let total = listing.entries.len();
            let truncated = total > MAX_ARCHIVE_ENTRIES;
            let mut entries = listing.entries;
            entries.truncate(MAX_ARCHIVE_ENTRIES);
            let noun = if total == 1 { "item" } else { "items" };
            FilePreview {
                path: display_path,
                name,
                kind: "archive".to_string(),
                language: "zip".to_string(),
                summary: format!(
                    "{total} {noun} · {} uncompressed · {} archive",
                    format_byte_size(listing.uncompressed),
                    format_byte_size(total_bytes)
                ),
                entries,
                truncated,
                ..FilePreview::default()
            }
        }
        Err(()) => binary_preview(path, display_path, name, total_bytes),
    }
}

fn binary_preview(
    path: &Path,
    display_path: String,
    name: String,
    total_bytes: u64,
) -> FilePreview {
    let ext = path
        .extension()
        .and_then(|item| item.to_str())
        .map(|item| format!(".{item}"))
        .unwrap_or_else(|| "binary".to_string());
    FilePreview {
        path: display_path,
        name,
        kind: "binary".to_string(),
        language: ext.clone(),
        summary: format!("Binary file · {} · {ext}", format_byte_size(total_bytes)),
        ..FilePreview::default()
    }
}

fn image_summary(label: &str, width: u32, height: u32, bytes: u64) -> String {
    let size = format_byte_size(bytes);
    if width > 0 && height > 0 {
        format!("{label} image · {width} × {height} · {size}")
    } else {
        format!("{label} image · {size}")
    }
}

fn media_summary(
    label: &str,
    kind_word: &str,
    duration_ms: u64,
    width: u32,
    height: u32,
    bytes: u64,
    include_frame: bool,
) -> String {
    let mut parts = vec![format!("{label} {kind_word}")];
    if duration_ms > 0 {
        parts.push(format_duration(duration_ms));
    }
    if include_frame && width > 0 && height > 0 {
        parts.push(format!("{width} × {height}"));
    }
    parts.push(format_byte_size(bytes));
    parts.join(" · ")
}

fn format_duration(duration_ms: u64) -> String {
    let total_secs = duration_ms / 1000;
    let hours = total_secs / 3600;
    let minutes = (total_secs % 3600) / 60;
    let seconds = total_secs % 60;
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}

fn image_pixel_size(path: &Path) -> Option<(u32, u32)> {
    if let Some(size) = platform_image_size(path)
        && size.0 > 0
        && size.1 > 0
    {
        return Some(size);
    }
    let bytes = read_prefix(path, 1024 * 1024)?;
    header_dimensions(&bytes)
}

fn read_prefix(path: &Path, max: usize) -> Option<Vec<u8>> {
    let mut file = File::open(path).ok()?;
    let mut buffer = vec![0_u8; max];
    let read = file.read(&mut buffer).ok()?;
    buffer.truncate(read);
    Some(buffer)
}

fn header_dimensions(data: &[u8]) -> Option<(u32, u32)> {
    png_dimensions(data)
        .or_else(|| gif_dimensions(data))
        .or_else(|| bmp_dimensions(data))
        .or_else(|| webp_dimensions(data))
        .or_else(|| jpeg_dimensions(data))
}

fn png_dimensions(data: &[u8]) -> Option<(u32, u32)> {
    if data.len() < 24 || &data[..8] != b"\x89PNG\r\n\x1a\n" || &data[12..16] != b"IHDR" {
        return None;
    }
    let width = u32::from_be_bytes(data[16..20].try_into().ok()?);
    let height = u32::from_be_bytes(data[20..24].try_into().ok()?);
    positive_size(width, height)
}

fn gif_dimensions(data: &[u8]) -> Option<(u32, u32)> {
    if data.len() < 10 || (&data[..6] != b"GIF87a" && &data[..6] != b"GIF89a") {
        return None;
    }
    let width = u16::from_le_bytes([data[6], data[7]]) as u32;
    let height = u16::from_le_bytes([data[8], data[9]]) as u32;
    positive_size(width, height)
}

fn bmp_dimensions(data: &[u8]) -> Option<(u32, u32)> {
    if data.len() < 26 || &data[..2] != b"BM" {
        return None;
    }
    let header = u32::from_le_bytes(data[14..18].try_into().ok()?);
    if header == 12 {
        if data.len() < 22 {
            return None;
        }
        let width = u16::from_le_bytes([data[18], data[19]]) as u32;
        let height = u16::from_le_bytes([data[20], data[21]]) as u32;
        return positive_size(width, height);
    }
    let width = i32::from_le_bytes(data[18..22].try_into().ok()?).unsigned_abs();
    let height = i32::from_le_bytes(data[22..26].try_into().ok()?).unsigned_abs();
    positive_size(width, height)
}

fn webp_dimensions(data: &[u8]) -> Option<(u32, u32)> {
    if data.len() < 30 || &data[..4] != b"RIFF" || &data[8..12] != b"WEBP" {
        return None;
    }
    let mut offset = 12usize;
    while offset + 8 <= data.len() {
        let tag = &data[offset..offset + 4];
        let size = u32::from_le_bytes(data[offset + 4..offset + 8].try_into().ok()?) as usize;
        let payload = offset + 8;
        if tag == b"VP8X" && data.len() >= payload + 10 {
            let width = 1 + u32::from_le_bytes([
                data[payload + 4],
                data[payload + 5],
                data[payload + 6],
                0,
            ]);
            let height = 1 + u32::from_le_bytes([
                data[payload + 7],
                data[payload + 8],
                data[payload + 9],
                0,
            ]);
            return positive_size(width, height);
        }
        if tag == b"VP8 " && data.len() >= payload + 10 {
            let keyframe = data[payload] & 1 == 0;
            if keyframe && data[payload + 3..payload + 6] == [0x9d, 0x01, 0x2a] {
                let width =
                    u32::from(u16::from_le_bytes([data[payload + 6], data[payload + 7]])) & 0x3fff;
                let height =
                    u32::from(u16::from_le_bytes([data[payload + 8], data[payload + 9]])) & 0x3fff;
                return positive_size(width, height);
            }
        }
        if tag == b"VP8L" && data.len() >= payload + 5 && data[payload] == 0x2f {
            let bits = u32::from_le_bytes(data[payload + 1..payload + 5].try_into().ok()?);
            let width = (bits & 0x3fff) + 1;
            let height = ((bits >> 14) & 0x3fff) + 1;
            return positive_size(width, height);
        }
        let padded = size + (size & 1);
        offset = payload.checked_add(padded)?;
    }
    None
}

fn jpeg_dimensions(data: &[u8]) -> Option<(u32, u32)> {
    if data.len() < 4 || data[0] != 0xff || data[1] != 0xd8 {
        return None;
    }
    let mut index = 2usize;
    while index + 1 < data.len() {
        if data[index] != 0xff {
            return None;
        }
        while index < data.len() && data[index] == 0xff {
            index += 1;
        }
        if index >= data.len() {
            return None;
        }
        let marker = data[index];
        index += 1;
        if marker == 0x01 || marker == 0xd8 || (0xd0..=0xd9).contains(&marker) {
            continue;
        }
        if index + 1 >= data.len() {
            return None;
        }
        let length = usize::from(u16::from_be_bytes([data[index], data[index + 1]]));
        if length < 2 || index.checked_add(length)? > data.len() {
            return None;
        }
        let sof = matches!(
            marker,
            0xc0 | 0xc1
                | 0xc2
                | 0xc3
                | 0xc5
                | 0xc6
                | 0xc7
                | 0xc9
                | 0xca
                | 0xcb
                | 0xcd
                | 0xce
                | 0xcf
        );
        if sof {
            if length < 7 {
                return None;
            }
            let height = u32::from(u16::from_be_bytes([data[index + 3], data[index + 4]]));
            let width = u32::from(u16::from_be_bytes([data[index + 5], data[index + 6]]));
            return positive_size(width, height);
        }
        if marker == 0xda {
            return None;
        }
        index += length;
    }
    None
}

fn positive_size(width: u32, height: u32) -> Option<(u32, u32)> {
    if width == 0 || height == 0 {
        None
    } else {
        Some((width, height))
    }
}

fn png_file_dimensions(path: &Path) -> Option<(u32, u32)> {
    let mut file = File::open(path).ok()?;
    let mut header = [0_u8; 24];
    file.read_exact(&mut header).ok()?;
    png_dimensions(&header)
}

struct ZipListing {
    entries: Vec<PreviewDirEntry>,
    uncompressed: u64,
}

struct ZipItem {
    name: String,
    path: String,
    is_dir: bool,
    size: u64,
}

fn read_zip_listing(path: &Path) -> Result<ZipListing, ()> {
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
    let mut central = vec![0_u8; cd_size as usize];
    file.read_exact(&mut central).map_err(|_| ())?;
    parse_central_directory(&central, entries)
}

fn find_eocd(tail: &[u8]) -> Option<usize> {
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

fn read_zip64(file: &mut File, eocd_abs: u64) -> Result<Option<(u64, u64, u64)>, ()> {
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

fn parse_central_directory(central: &[u8], expected: u64) -> Result<ZipListing, ()> {
    let mut cursor = 0usize;
    let mut items: Vec<ZipItem> = Vec::new();
    let mut parsed = 0u64;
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
        let (size, _) = zip64_sizes(extra, uncompressed, compressed, local_offset)?;
        let raw_name = decode_zip_name(name_bytes, flags);
        if let Some(item) = zip_item(&raw_name, method_host, external, size) {
            add_parents(&mut items, &item.path);
            upsert_item(&mut items, item);
        }
        parsed += 1;
        if parsed > 100_000 {
            return Err(());
        }
        cursor = next;
    }
    if cursor != central.len() || (expected > 0 && parsed != expected && expected != 0xffff) {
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
    let uncompressed = items
        .iter()
        .filter(|item| !item.is_dir)
        .map(|item| item.size)
        .sum();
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
        uncompressed,
    })
}

fn zip_item(raw_name: &str, version_made: u16, external: u32, size: u64) -> Option<ZipItem> {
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
    })
}

fn zip_is_dir(name: &str, version_made: u16, external: u32) -> bool {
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

fn add_parents(items: &mut Vec<ZipItem>, path: &str) {
    let mut rest = path;
    while let Some((parent, _)) = rest.rsplit_once('/') {
        if parent.is_empty() {
            break;
        }
        if let Some(item) = zip_item(&format!("{parent}/"), 0, 0x10, 0) {
            upsert_item(items, item);
        }
        rest = parent;
    }
}

fn upsert_item(items: &mut Vec<ZipItem>, item: ZipItem) {
    if let Some(existing) = items.iter_mut().find(|entry| entry.path == item.path) {
        if item.is_dir {
            existing.is_dir = true;
            existing.size = 0;
            existing.name = item.name;
        } else if !existing.is_dir {
            existing.size = item.size;
        }
        return;
    }
    items.push(item);
}

fn zip64_sizes(
    extra: &[u8],
    uncompressed: u32,
    compressed: u32,
    offset: u32,
) -> Result<(u64, u64), ()> {
    if uncompressed != u32::MAX && compressed != u32::MAX && offset != u32::MAX {
        return Ok((u64::from(uncompressed), u64::from(compressed)));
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
        }
        return Ok((expanded_uncompressed, expanded_compressed));
    }
    Err(())
}

fn decode_zip_name(bytes: &[u8], flags: u16) -> String {
    if flags & 0x800 != 0 || std::str::from_utf8(bytes).is_ok() {
        String::from_utf8_lossy(bytes).into_owned()
    } else {
        bytes.iter().map(|byte| char::from(*byte)).collect()
    }
}

fn u16_at(bytes: &[u8], index: usize) -> u16 {
    u16::from_le_bytes([bytes[index], bytes[index + 1]])
}

fn u32_at(bytes: &[u8], index: usize) -> u32 {
    u32::from_le_bytes([
        bytes[index],
        bytes[index + 1],
        bytes[index + 2],
        bytes[index + 3],
    ])
}

fn cache_dir() -> PathBuf {
    let dir = dirs::cache_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("spark")
        .join("previews");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

fn cache_path(source: &Path, page: u32) -> std::io::Result<PathBuf> {
    let meta = std::fs::metadata(source)?;
    let modified = meta
        .modified()
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok());
    let secs = modified.map(|time| time.as_secs()).unwrap_or(0);
    let nanos = modified.map(|time| time.subsec_nanos()).unwrap_or(0);
    let identity = std::fs::canonicalize(source).unwrap_or_else(|_| source.to_path_buf());
    let mut hash = 0xcbf29ce484222325u64;
    mix_hash(&mut hash, identity.as_os_str().as_encoded_bytes());
    mix_hash(&mut hash, &secs.to_le_bytes());
    mix_hash(&mut hash, &nanos.to_le_bytes());
    mix_hash(&mut hash, &meta.len().to_le_bytes());
    mix_hash(&mut hash, &page.to_le_bytes());
    Ok(cache_dir().join(format!("{hash:016x}.png")))
}

fn mix_hash(hash: &mut u64, bytes: &[u8]) {
    for byte in bytes {
        *hash ^= u64::from(*byte);
        *hash = hash.wrapping_mul(0x1000_0000_01b3);
    }
    *hash ^= 0xff;
}

fn atomic_write(final_path: &Path, bytes: &[u8]) -> bool {
    let _ = std::fs::create_dir_all(final_path.parent().unwrap_or_else(|| Path::new(".")));
    let part = part_path(final_path);
    let mut file = match File::create(&part) {
        Ok(file) => file,
        Err(_) => return false,
    };
    if file.write_all(bytes).is_err() || file.sync_all().is_err() {
        drop(file);
        let _ = std::fs::remove_file(&part);
        return false;
    }
    drop(file);
    if std::fs::rename(&part, final_path).is_err() {
        let _ = std::fs::remove_file(&part);
        return false;
    }
    true
}

fn part_path(final_path: &Path) -> PathBuf {
    use std::sync::atomic::{AtomicU64, Ordering};
    static SEQ: AtomicU64 = AtomicU64::new(1);
    let seq = SEQ.fetch_add(1, Ordering::Relaxed);
    let stem = final_path
        .file_stem()
        .and_then(|value| value.to_str())
        .unwrap_or("preview");
    final_path.with_file_name(format!("{stem}.part.{}.{seq}.png", std::process::id()))
}

fn cached_render(
    path: &Path,
    page: u32,
    render: impl FnOnce() -> Option<Vec<u8>>,
) -> Option<PathBuf> {
    let dest = cache_path(path, page).ok()?;
    if std::fs::metadata(&dest).is_ok() {
        return Some(dest);
    }
    let bytes = render()?;
    if !bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return None;
    }
    if atomic_write(&dest, &bytes) {
        Some(dest)
    } else {
        None
    }
}

fn platform_image_size(path: &Path) -> Option<(u32, u32)> {
    #[cfg(target_os = "macos")]
    {
        macos::image_size(path)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = path;
        None
    }
}

fn platform_pdf(path: &Path, page: u32) -> Option<(u32, u32, String, u32, u32)> {
    #[cfg(target_os = "macos")]
    {
        macos::pdf_preview(path, page)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (path, page);
        None
    }
}

fn platform_quicklook(path: &Path) -> Option<Vec<u8>> {
    #[cfg(target_os = "macos")]
    {
        macos::quicklook_png(path)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = path;
        None
    }
}

fn platform_media(path: &Path) -> Option<(u64, u32, u32)> {
    #[cfg(target_os = "macos")]
    {
        macos::media_info(path)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = path;
        None
    }
}

#[cfg(target_os = "macos")]
mod macos {
    use std::ffi::{CStr, c_char, c_void};
    use std::path::Path;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex, Once};
    use std::time::{Duration, Instant};

    use super::{RENDER_TIMEOUT, atomic_write, cache_path, png_dimensions};

    #[cfg(target_arch = "aarch64")]
    type ObjcBool = bool;
    #[cfg(not(target_arch = "aarch64"))]
    type ObjcBool = i8;

    const BLOCK_HAS_COPY_DISPOSE: i32 = 1 << 25;
    const BLOCK_HAS_SIGNATURE: i32 = 1 << 30;
    const UTF8: u32 = 0x0800_0100;

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct CGSize {
        width: f64,
        height: f64,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct CGPoint {
        x: f64,
        y: f64,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct CGRect {
        origin: CGPoint,
        size: CGSize,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct CGAffineTransform {
        a: f64,
        b: f64,
        c: f64,
        d: f64,
        tx: f64,
        ty: f64,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct CMTime {
        value: i64,
        timescale: i32,
        flags: u32,
        epoch: i64,
    }

    struct RenderSlot {
        done: AtomicBool,
        success: AtomicBool,
        run_loop: AtomicUsize,
        png: Mutex<Vec<u8>>,
    }

    #[repr(C)]
    struct ThumbBlock {
        isa: *const c_void,
        flags: i32,
        reserved: i32,
        invoke: unsafe extern "C" fn(*mut ThumbBlock, *mut c_void, *mut c_void),
        descriptor: *const BlockDescriptor,
        slot: *const RenderSlot,
    }

    #[repr(C)]
    struct BlockDescriptor {
        reserved: usize,
        size: usize,
        copy: unsafe extern "C" fn(*mut c_void, *const c_void),
        dispose: unsafe extern "C" fn(*const c_void),
        signature: *const u8,
    }

    unsafe impl Sync for BlockDescriptor {}

    static THUMB_DESCRIPTOR: BlockDescriptor = BlockDescriptor {
        reserved: 0,
        size: std::mem::size_of::<ThumbBlock>(),
        copy: block_copy,
        dispose: block_dispose,
        signature: c"v@?@@".as_ptr().cast(),
    };

    #[allow(clippy::duplicated_attributes)]
    #[link(name = "objc", kind = "dylib")]
    #[link(name = "System", kind = "dylib")]
    #[link(name = "Foundation", kind = "framework")]
    #[link(name = "AppKit", kind = "framework")]
    #[link(name = "CoreFoundation", kind = "framework")]
    #[link(name = "CoreGraphics", kind = "framework")]
    #[link(name = "ImageIO", kind = "framework")]
    #[link(name = "CoreMedia", kind = "framework")]
    unsafe extern "C" {
        fn objc_getClass(name: *const c_char) -> *mut c_void;
        fn sel_registerName(name: *const c_char) -> *const c_void;
        fn objc_msgSend();
        #[cfg(target_arch = "x86_64")]
        fn objc_msgSend_stret();
        fn pthread_main_np() -> i32;
        fn dlopen(path: *const c_char, mode: i32) -> *mut c_void;

        static _NSConcreteStackBlock: c_void;
        static kCFRunLoopDefaultMode: *const c_void;
        static kCGImagePropertyPixelWidth: *const c_void;
        static kCGImagePropertyPixelHeight: *const c_void;

        fn CFRelease(value: *const c_void);
        fn CFStringCreateWithCString(
            alloc: *const c_void,
            cstr: *const c_char,
            encoding: u32,
        ) -> *const c_void;
        fn CFURLCreateFromFileSystemRepresentation(
            alloc: *const c_void,
            buffer: *const u8,
            len: isize,
            is_directory: u8,
        ) -> *const c_void;
        fn CFDataCreateMutable(alloc: *const c_void, capacity: isize) -> *mut c_void;
        fn CFDataGetBytePtr(data: *const c_void) -> *const u8;
        fn CFDataGetLength(data: *const c_void) -> isize;
        fn CFDictionaryGetValue(dict: *const c_void, key: *const c_void) -> *const c_void;
        fn CFNumberGetValue(number: *const c_void, kind: isize, value: *mut c_void) -> u8;
        fn CFRunLoopGetCurrent() -> *mut c_void;
        fn CFRunLoopWakeUp(run_loop: *mut c_void);
        fn CFRunLoopRunInMode(mode: *const c_void, seconds: f64, return_after: u8) -> i32;

        fn CGImageSourceCreateWithURL(url: *const c_void, options: *const c_void) -> *mut c_void;
        fn CGImageSourceCopyPropertiesAtIndex(
            source: *mut c_void,
            index: usize,
            options: *const c_void,
        ) -> *const c_void;
        fn CGImageDestinationCreateWithData(
            data: *mut c_void,
            type_id: *const c_void,
            count: usize,
            options: *const c_void,
        ) -> *mut c_void;
        fn CGImageDestinationAddImage(
            dest: *mut c_void,
            image: *mut c_void,
            properties: *const c_void,
        );
        fn CGImageDestinationFinalize(dest: *mut c_void) -> bool;
        fn CGImageRetain(image: *mut c_void) -> *mut c_void;
        fn CGColorSpaceCreateDeviceRGB() -> *mut c_void;
        fn CGBitmapContextCreate(
            data: *mut c_void,
            width: usize,
            height: usize,
            bits: usize,
            bytes_per_row: usize,
            space: *mut c_void,
            bitmap_info: u32,
        ) -> *mut c_void;
        fn CGContextSetRGBFillColor(ctx: *mut c_void, r: f64, g: f64, b: f64, a: f64);
        fn CGContextFillRect(ctx: *mut c_void, rect: CGRect);
        fn CGContextConcatCTM(ctx: *mut c_void, transform: CGAffineTransform);
        fn CGBitmapContextCreateImage(ctx: *mut c_void) -> *mut c_void;

        fn CGPDFDocumentCreateWithURL(url: *const c_void) -> *mut c_void;
        fn CGPDFDocumentRelease(doc: *mut c_void);
        fn CGPDFDocumentGetNumberOfPages(doc: *mut c_void) -> usize;
        fn CGPDFDocumentGetPage(doc: *mut c_void, page: usize) -> *mut c_void;
        fn CGPDFPageGetBoxRect(page: *mut c_void, pdf_box: i32) -> CGRect;
        fn CGPDFPageGetDrawingTransform(
            page: *mut c_void,
            pdf_box: i32,
            rect: CGRect,
            rotate: i32,
            preserve_aspect: bool,
        ) -> CGAffineTransform;
        fn CGContextDrawPDFPage(ctx: *mut c_void, page: *mut c_void);
        fn CMTimeGetSeconds(time: CMTime) -> f64;
    }

    struct Cf(*const c_void);

    impl Drop for Cf {
        fn drop(&mut self) {
            if !(!self.0.is_null()) {
                return;
            }
            unsafe { CFRelease(self.0) }
        }
    }

    struct Retained(*mut c_void);

    impl Drop for Retained {
        fn drop(&mut self) {
            if !(!self.0.is_null()) {
                return;
            }
            unsafe {
                msg0(self.0, sel(c"release"));
            }
        }
    }

    struct AutoreleasePool(*mut c_void);

    impl AutoreleasePool {
        fn new() -> Option<Self> {
            unsafe {
                let pool = msg0(class(c"NSAutoreleasePool")?, sel(c"alloc"));
                let pool = msg0(pool, sel(c"init"));
                if pool.is_null() {
                    None
                } else {
                    Some(Self(pool))
                }
            }
        }
    }

    impl Drop for AutoreleasePool {
        fn drop(&mut self) {
            if !(!self.0.is_null()) {
                return;
            }
            unsafe {
                msg0(self.0, sel(c"drain"));
            }
        }
    }

    pub(super) fn image_size(path: &Path) -> Option<(u32, u32)> {
        load_frameworks();
        unsafe {
            let bytes = path.as_os_str().as_encoded_bytes();
            let url = CFURLCreateFromFileSystemRepresentation(
                std::ptr::null(),
                bytes.as_ptr(),
                bytes.len() as isize,
                0,
            );
            if url.is_null() {
                return None;
            }
            let _url = Cf(url);
            let source = CGImageSourceCreateWithURL(url, std::ptr::null());
            if source.is_null() {
                return None;
            }
            let _source = Cf(source);
            let props = CGImageSourceCopyPropertiesAtIndex(source, 0, std::ptr::null());
            if props.is_null() {
                return None;
            }
            let _props = Cf(props);
            let width = dict_u32(props, kCGImagePropertyPixelWidth)?;
            let height = dict_u32(props, kCGImagePropertyPixelHeight)?;
            if width == 0 || height == 0 {
                None
            } else {
                Some((width, height))
            }
        }
    }

    pub(super) fn pdf_preview(path: &Path, page: u32) -> Option<(u32, u32, String, u32, u32)> {
        run_off_main({
            let path = path.to_path_buf();
            move || pdf_preview_now(&path, page)
        })
        .flatten()
    }

    pub(super) fn quicklook_png(path: &Path) -> Option<Vec<u8>> {
        run_off_main({
            let path = path.to_path_buf();
            move || quicklook_now(&path)
        })
        .flatten()
    }

    pub(super) fn media_info(path: &Path) -> Option<(u64, u32, u32)> {
        run_off_main({
            let path = path.to_path_buf();
            move || media_info_now(&path)
        })
        .flatten()
    }

    fn pdf_preview_now(path: &Path, page: u32) -> Option<(u32, u32, String, u32, u32)> {
        load_frameworks();
        let _pool = AutoreleasePool::new()?;
        let count = pdfkit_count(path).or_else(|| cgpdf_count(path))?;
        if count == 0 {
            return None;
        }
        let clamped = if page == 0 { 1 } else { page }.clamp(1, count);
        let dest = cache_path(path, clamped).ok()?;
        if std::fs::metadata(&dest).is_ok() {
            let (width, height) = super::png_file_dimensions(&dest).unwrap_or((0, 0));
            return Some((
                clamped,
                count,
                dest.to_string_lossy().into_owned(),
                width,
                height,
            ));
        }
        let bytes = pdfkit_png(path, clamped).or_else(|| cgpdf_png(path, clamped))?;
        if !bytes.starts_with(b"\x89PNG\r\n\x1a\n") || !atomic_write(&dest, &bytes) {
            return None;
        }
        let (width, height) = png_dimensions(&bytes).unwrap_or((0, 0));
        Some((
            clamped,
            count,
            dest.to_string_lossy().into_owned(),
            width,
            height,
        ))
    }

    fn pdfkit_count(path: &Path) -> Option<u32> {
        let doc = pdf_document(path)?;
        let count = unsafe { msg_usize(doc.0, sel(c"pageCount")) };
        u32::try_from(count).ok().filter(|count| *count > 0)
    }

    fn pdfkit_png(path: &Path, page: u32) -> Option<Vec<u8>> {
        let doc = pdf_document(path)?;
        unsafe {
            let index = usize::try_from(page.saturating_sub(1)).ok()?;
            let pdf_page = msg_usize_obj(doc.0, sel(c"pageAtIndex:"), index);
            if pdf_page.is_null() {
                return None;
            }
            let image = msg_size_isize(
                pdf_page,
                sel(c"thumbnailOfSize:forBox:"),
                CGSize {
                    width: 1024.0,
                    height: 1024.0,
                },
                0,
            );
            if image.is_null() {
                return None;
            }
            nsimage_png(image)
        }
    }

    fn pdf_document(path: &Path) -> Option<Retained> {
        unsafe {
            let url = file_url(path)?;
            let doc = msg1(
                msg0(class(c"PDFDocument")?, sel(c"alloc")),
                sel(c"initWithURL:"),
                url,
            );
            if doc.is_null() {
                None
            } else {
                Some(Retained(doc))
            }
        }
    }

    fn cgpdf_count(path: &Path) -> Option<u32> {
        let doc = cgpdf_document(path)?;
        let count = unsafe { CGPDFDocumentGetNumberOfPages(doc.0) };
        u32::try_from(count).ok().filter(|count| *count > 0)
    }

    fn cgpdf_png(path: &Path, page: u32) -> Option<Vec<u8>> {
        let doc = cgpdf_document(path)?;
        unsafe {
            let pdf_page = CGPDFDocumentGetPage(doc.0, usize::try_from(page).ok()?);
            if pdf_page.is_null() {
                return None;
            }
            let media = CGPDFPageGetBoxRect(pdf_page, 0);
            if media.size.width < 1.0 || media.size.height < 1.0 {
                return None;
            }
            let edge = media.size.width.max(media.size.height);
            let scale = 1024.0 / edge;
            let pix_w = (media.size.width * scale).round().clamp(1.0, 4096.0) as usize;
            let pix_h = (media.size.height * scale).round().clamp(1.0, 4096.0) as usize;
            let mut pixels = vec![255_u8; pix_w.checked_mul(pix_h)?.checked_mul(4)?];
            let space = CGColorSpaceCreateDeviceRGB();
            if space.is_null() {
                return None;
            }
            let _space = Cf(space);
            let ctx = CGBitmapContextCreate(
                pixels.as_mut_ptr().cast(),
                pix_w,
                pix_h,
                8,
                pix_w * 4,
                space,
                1 | (4 << 12),
            );
            if ctx.is_null() {
                return None;
            }
            let _ctx = Cf(ctx);
            let dest = CGRect {
                origin: CGPoint { x: 0.0, y: 0.0 },
                size: CGSize {
                    width: pix_w as f64,
                    height: pix_h as f64,
                },
            };
            CGContextSetRGBFillColor(ctx, 1.0, 1.0, 1.0, 1.0);
            CGContextFillRect(ctx, dest);
            let transform = CGPDFPageGetDrawingTransform(pdf_page, 0, dest, 0, true);
            CGContextConcatCTM(ctx, transform);
            CGContextDrawPDFPage(ctx, pdf_page);
            let image = CGBitmapContextCreateImage(ctx);
            if image.is_null() {
                return None;
            }
            let _image = Cf(image);
            cgimage_png(image)
        }
    }

    struct PdfDoc(*mut c_void);

    impl Drop for PdfDoc {
        fn drop(&mut self) {
            if !(!self.0.is_null()) {
                return;
            }
            unsafe { CGPDFDocumentRelease(self.0) }
        }
    }

    fn cgpdf_document(path: &Path) -> Option<PdfDoc> {
        unsafe {
            let bytes = path.as_os_str().as_encoded_bytes();
            let url = CFURLCreateFromFileSystemRepresentation(
                std::ptr::null(),
                bytes.as_ptr(),
                bytes.len() as isize,
                0,
            );
            if url.is_null() {
                return None;
            }
            let _url = Cf(url);
            let doc = CGPDFDocumentCreateWithURL(url);
            if doc.is_null() {
                None
            } else {
                Some(PdfDoc(doc))
            }
        }
    }

    fn quicklook_now(path: &Path) -> Option<Vec<u8>> {
        load_frameworks();
        if unsafe { pthread_main_np() } != 0 {
            return None;
        }
        let _pool = AutoreleasePool::new()?;
        let url = file_url(path)?;
        let request = unsafe {
            let request = msg_ql_init(
                msg0(class(c"QLThumbnailGenerationRequest")?, sel(c"alloc")),
                sel(c"initWithFileAtURL:size:scale:representationTypes:"),
                url,
                CGSize {
                    width: 512.0,
                    height: 512.0,
                },
                2.0,
                4,
            );
            if request.is_null() {
                return None;
            }
            let icon = sel(c"setIconMode:");
            if msg_bool(request, sel(c"respondsToSelector:"), icon) {
                msg_set_bool(request, icon, objc_no());
            }
            Retained(request)
        };
        let slot = Arc::new(RenderSlot {
            done: AtomicBool::new(false),
            success: AtomicBool::new(false),
            run_loop: AtomicUsize::new(0),
            png: Mutex::new(Vec::new()),
        });
        unsafe {
            slot.run_loop
                .store(CFRunLoopGetCurrent() as usize, Ordering::Release);
        }
        let mut block = ThumbBlock {
            isa: std::ptr::addr_of!(_NSConcreteStackBlock).cast(),
            flags: BLOCK_HAS_COPY_DISPOSE | BLOCK_HAS_SIGNATURE,
            reserved: 0,
            invoke: on_thumbnail,
            descriptor: std::ptr::addr_of!(THUMB_DESCRIPTOR),
            slot: Arc::as_ptr(&slot),
        };
        let generator = unsafe { msg0(class(c"QLThumbnailGenerator")?, sel(c"sharedGenerator")) };
        if generator.is_null() {
            return None;
        }
        unsafe {
            msg_void2(
                generator,
                sel(c"generateBestRepresentationForRequest:completionHandler:"),
                request.0,
                (&raw mut block).cast(),
            );
        }
        let started = Instant::now();
        while !slot.done.load(Ordering::Acquire) {
            if started.elapsed() >= RENDER_TIMEOUT {
                break;
            }
            let remain = (RENDER_TIMEOUT - started.elapsed()).as_secs_f64().min(0.05);
            unsafe {
                let mode = kCFRunLoopDefaultMode;
                if mode.is_null() {
                    std::thread::sleep(Duration::from_millis(20));
                } else {
                    let _ = CFRunLoopRunInMode(mode, remain, 1);
                }
            }
        }
        if !slot.success.load(Ordering::Acquire) {
            return None;
        }
        let png = std::mem::take(&mut *slot.png.lock().unwrap_or_else(|err| err.into_inner()));
        png.starts_with(b"\x89PNG\r\n\x1a\n").then_some(png)
    }

    fn media_info_now(path: &Path) -> Option<(u64, u32, u32)> {
        load_frameworks();
        let _pool = AutoreleasePool::new()?;
        let url = file_url(path)?;
        unsafe {
            let asset = msg2(
                class(c"AVURLAsset")?,
                sel(c"URLAssetWithURL:options:"),
                url,
                std::ptr::null_mut(),
            );
            if asset.is_null() {
                return None;
            }
            let seconds = CMTimeGetSeconds(msg_cmtime(asset, sel(c"duration")));
            let duration_ms = if seconds.is_finite() && seconds > 0.0 {
                (seconds * 1000.0).round() as u64
            } else {
                0
            };
            let mut width = 0u32;
            let mut height = 0u32;
            let media = ns_string(c"vide")?;
            let tracks = msg1(asset, sel(c"tracksWithMediaType:"), media);
            if !tracks.is_null() && msg_usize(tracks, sel(c"count")) > 0 {
                let track = msg_usize_obj(tracks, sel(c"objectAtIndex:"), 0);
                if !track.is_null() {
                    let size = msg_size(track, sel(c"naturalSize"));
                    let mut frame_w = size.width.abs();
                    let mut frame_h = size.height.abs();
                    let transform = msg_transform(track, sel(c"preferredTransform"));
                    if transform.b.abs() > transform.a.abs() {
                        std::mem::swap(&mut frame_w, &mut frame_h);
                    }
                    if frame_w.is_finite()
                        && frame_h.is_finite()
                        && frame_w > 0.0
                        && frame_h > 0.0
                        && frame_w < 100_000.0
                        && frame_h < 100_000.0
                    {
                        width = frame_w.round() as u32;
                        height = frame_h.round() as u32;
                    }
                }
            }
            Some((duration_ms, width, height))
        }
    }

    unsafe extern "C" fn block_copy(_dst: *mut c_void, src: *const c_void) {
        if src.is_null() {
            return;
        }
        unsafe {
            let block = &*src.cast::<ThumbBlock>();
            if !block.slot.is_null() {
                Arc::increment_strong_count(block.slot);
            }
        }
    }

    unsafe extern "C" fn block_dispose(src: *const c_void) {
        if src.is_null() {
            return;
        }
        unsafe {
            let block = &*src.cast::<ThumbBlock>();
            if !block.slot.is_null() {
                Arc::decrement_strong_count(block.slot);
            }
        }
    }

    unsafe extern "C" fn on_thumbnail(
        block: *mut ThumbBlock,
        rep: *mut c_void,
        _error: *mut c_void,
    ) {
        if block.is_null() {
            return;
        }
        unsafe {
            let slot_ptr = (*block).slot;
            if slot_ptr.is_null() {
                return;
            }
            let slot = &*slot_ptr;
            let _pool = AutoreleasePool::new();
            if !rep.is_null()
                && let Some(bytes) = representation_png(rep)
            {
                *slot.png.lock().unwrap_or_else(|err| err.into_inner()) = bytes;
                slot.success.store(true, Ordering::Release);
            }
            slot.done.store(true, Ordering::Release);
            let run_loop = slot.run_loop.load(Ordering::Acquire) as *mut c_void;
            if !run_loop.is_null() {
                CFRunLoopWakeUp(run_loop);
            }
        }
    }

    unsafe fn representation_png(rep: *mut c_void) -> Option<Vec<u8>> {
        unsafe {
            let image = msg0(rep, sel(c"CGImage"));
            if !image.is_null() {
                let retained = CGImageRetain(image);
                let _image = Cf(retained);
                if let Some(bytes) = cgimage_png(retained) {
                    return Some(bytes);
                }
            }
            let nsimage = msg0(rep, sel(c"NSImage"));
            if nsimage.is_null() {
                None
            } else {
                nsimage_png(nsimage)
            }
        }
    }

    unsafe fn cgimage_png(image: *mut c_void) -> Option<Vec<u8>> {
        unsafe {
            if image.is_null() {
                return None;
            }
            let data = CFDataCreateMutable(std::ptr::null(), 0);
            if data.is_null() {
                return None;
            }
            let _data = Cf(data);
            let kind = cf_string("public.png")?;
            let _kind = Cf(kind);
            let dest = CGImageDestinationCreateWithData(data, kind, 1, std::ptr::null());
            if dest.is_null() {
                return None;
            }
            let _dest = Cf(dest);
            CGImageDestinationAddImage(dest, image, std::ptr::null());
            if !CGImageDestinationFinalize(dest) {
                return None;
            }
            let ptr = CFDataGetBytePtr(data);
            let len = CFDataGetLength(data);
            if ptr.is_null() || len <= 0 {
                return None;
            }
            Some(std::slice::from_raw_parts(ptr, len as usize).to_vec())
        }
    }

    unsafe fn nsimage_png(image: *mut c_void) -> Option<Vec<u8>> {
        unsafe {
            let tiff = msg0(image, sel(c"TIFFRepresentation"));
            if tiff.is_null() {
                return None;
            }
            let rep = msg1(class(c"NSBitmapImageRep")?, sel(c"imageRepWithData:"), tiff);
            if rep.is_null() {
                return None;
            }
            let properties = msg0(class(c"NSDictionary")?, sel(c"dictionary"));
            let encoded = msg_usize_id(
                rep,
                sel(c"representationUsingType:properties:"),
                4,
                properties,
            );
            let data = if encoded.is_null() { tiff } else { encoded };
            data_bytes(data)
        }
    }

    unsafe fn data_bytes(data: *mut c_void) -> Option<Vec<u8>> {
        unsafe {
            if data.is_null() {
                return None;
            }
            let len = msg_usize(data, sel(c"length"));
            if len == 0 {
                return None;
            }
            let bytes = msg0(data, sel(c"bytes")) as *const u8;
            if bytes.is_null() {
                return None;
            }
            Some(std::slice::from_raw_parts(bytes, len).to_vec())
        }
    }

    fn file_url(path: &Path) -> Option<*mut c_void> {
        let text = path.to_string_lossy();
        let c_path = std::ffi::CString::new(text.as_ref()).ok()?;
        unsafe {
            let ns_path = ns_string(c_path.as_c_str())?;
            let url = msg1(class(c"NSURL")?, sel(c"fileURLWithPath:"), ns_path);
            if url.is_null() { None } else { Some(url) }
        }
    }

    fn load_frameworks() {
        static ONCE: Once = Once::new();
        ONCE.call_once(|| unsafe {
            for name in [
                c"/System/Library/Frameworks/QuickLookThumbnailing.framework/QuickLookThumbnailing",
                c"/System/Library/Frameworks/PDFKit.framework/PDFKit",
                c"/System/Library/Frameworks/AVFoundation.framework/AVFoundation",
                c"/System/Library/Frameworks/ImageIO.framework/ImageIO",
                c"/System/Library/Frameworks/AppKit.framework/AppKit",
            ] {
                let _ = dlopen(name.as_ptr(), 10);
            }
        });
    }

    fn run_off_main<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Option<T> {
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        if std::thread::Builder::new()
            .name("spark-preview".to_string())
            .spawn(move || {
                let _ = tx.send(work());
            })
            .is_err()
        {
            return None;
        }
        let started = Instant::now();
        let budget = Duration::from_secs(8);
        loop {
            match rx.recv_timeout(Duration::from_millis(20)) {
                Ok(value) => return Some(value),
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return None,
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                    if started.elapsed() > budget {
                        return None;
                    }
                    if unsafe { pthread_main_np() } != 0 {
                        unsafe {
                            let mode = kCFRunLoopDefaultMode;
                            if !mode.is_null() {
                                let _ = CFRunLoopRunInMode(mode, 0.02, 1);
                            }
                        }
                    }
                }
            }
        }
    }

    unsafe fn dict_u32(dict: *const c_void, key: *const c_void) -> Option<u32> {
        unsafe {
            let value = CFDictionaryGetValue(dict, key);
            if value.is_null() {
                return None;
            }
            let mut number = 0i64;
            if CFNumberGetValue(value, 4, (&raw mut number).cast()) == 0 {
                return None;
            }
            u32::try_from(number).ok()
        }
    }

    unsafe fn cf_string(text: &str) -> Option<*const c_void> {
        let c_text = std::ffi::CString::new(text).ok()?;
        unsafe {
            let value = CFStringCreateWithCString(std::ptr::null(), c_text.as_ptr(), UTF8);
            if value.is_null() { None } else { Some(value) }
        }
    }

    unsafe fn class(name: &CStr) -> Option<*mut c_void> {
        unsafe {
            let value = objc_getClass(name.as_ptr());
            if value.is_null() { None } else { Some(value) }
        }
    }

    fn sel(name: &CStr) -> *const c_void {
        unsafe { sel_registerName(name.as_ptr()) }
    }

    unsafe fn ns_string(text: &CStr) -> Option<*mut c_void> {
        unsafe {
            let value = msg1(
                class(c"NSString")?,
                sel(c"stringWithUTF8String:"),
                text.as_ptr().cast(),
            );
            if value.is_null() { None } else { Some(value) }
        }
    }

    fn objc_no() -> ObjcBool {
        #[cfg(target_arch = "aarch64")]
        {
            false
        }
        #[cfg(not(target_arch = "aarch64"))]
        {
            0
        }
    }

    fn objc_truthy(value: ObjcBool) -> bool {
        #[cfg(target_arch = "aarch64")]
        {
            value
        }
        #[cfg(not(target_arch = "aarch64"))]
        {
            value != 0
        }
    }

    unsafe fn msg0(recv: *mut c_void, selector: *const c_void) -> *mut c_void {
        unsafe {
            type Func = unsafe extern "C" fn(*mut c_void, *const c_void) -> *mut c_void;
            let func: Func = std::mem::transmute(objc_msgSend as *const ());
            func(recv, selector)
        }
    }

    unsafe fn msg1(recv: *mut c_void, selector: *const c_void, arg: *const c_void) -> *mut c_void {
        unsafe {
            type Func =
                unsafe extern "C" fn(*mut c_void, *const c_void, *const c_void) -> *mut c_void;
            let func: Func = std::mem::transmute(objc_msgSend as *const ());
            func(recv, selector, arg)
        }
    }

    unsafe fn msg2(
        recv: *mut c_void,
        selector: *const c_void,
        first: *mut c_void,
        second: *mut c_void,
    ) -> *mut c_void {
        unsafe {
            type Func = unsafe extern "C" fn(
                *mut c_void,
                *const c_void,
                *mut c_void,
                *mut c_void,
            ) -> *mut c_void;
            let func: Func = std::mem::transmute(objc_msgSend as *const ());
            func(recv, selector, first, second)
        }
    }

    unsafe fn msg_void2(
        recv: *mut c_void,
        selector: *const c_void,
        first: *mut c_void,
        second: *mut c_void,
    ) {
        unsafe {
            type Func = unsafe extern "C" fn(*mut c_void, *const c_void, *mut c_void, *mut c_void);
            let func: Func = std::mem::transmute(objc_msgSend as *const ());
            func(recv, selector, first, second);
        }
    }

    unsafe fn msg_bool(recv: *mut c_void, selector: *const c_void, arg: *const c_void) -> bool {
        unsafe {
            type Func = unsafe extern "C" fn(*mut c_void, *const c_void, *const c_void) -> ObjcBool;
            let func: Func = std::mem::transmute(objc_msgSend as *const ());
            objc_truthy(func(recv, selector, arg))
        }
    }

    unsafe fn msg_set_bool(recv: *mut c_void, selector: *const c_void, arg: ObjcBool) {
        unsafe {
            type Func = unsafe extern "C" fn(*mut c_void, *const c_void, ObjcBool);
            let func: Func = std::mem::transmute(objc_msgSend as *const ());
            func(recv, selector, arg);
        }
    }

    unsafe fn msg_usize(recv: *mut c_void, selector: *const c_void) -> usize {
        unsafe {
            type Func = unsafe extern "C" fn(*mut c_void, *const c_void) -> usize;
            let func: Func = std::mem::transmute(objc_msgSend as *const ());
            func(recv, selector)
        }
    }

    unsafe fn msg_usize_obj(recv: *mut c_void, selector: *const c_void, arg: usize) -> *mut c_void {
        unsafe {
            type Func = unsafe extern "C" fn(*mut c_void, *const c_void, usize) -> *mut c_void;
            let func: Func = std::mem::transmute(objc_msgSend as *const ());
            func(recv, selector, arg)
        }
    }

    unsafe fn msg_usize_id(
        recv: *mut c_void,
        selector: *const c_void,
        arg: usize,
        other: *mut c_void,
    ) -> *mut c_void {
        unsafe {
            type Func =
                unsafe extern "C" fn(*mut c_void, *const c_void, usize, *mut c_void) -> *mut c_void;
            let func: Func = std::mem::transmute(objc_msgSend as *const ());
            func(recv, selector, arg, other)
        }
    }

    unsafe fn msg_ql_init(
        recv: *mut c_void,
        selector: *const c_void,
        url: *mut c_void,
        size: CGSize,
        scale: f64,
        kinds: usize,
    ) -> *mut c_void {
        unsafe {
            type Func = unsafe extern "C" fn(
                *mut c_void,
                *const c_void,
                *mut c_void,
                CGSize,
                f64,
                usize,
            ) -> *mut c_void;
            let func: Func = std::mem::transmute(objc_msgSend as *const ());
            func(recv, selector, url, size, scale, kinds)
        }
    }

    unsafe fn msg_size_isize(
        recv: *mut c_void,
        selector: *const c_void,
        size: CGSize,
        box_kind: isize,
    ) -> *mut c_void {
        unsafe {
            type Func =
                unsafe extern "C" fn(*mut c_void, *const c_void, CGSize, isize) -> *mut c_void;
            let func: Func = std::mem::transmute(objc_msgSend as *const ());
            func(recv, selector, size, box_kind)
        }
    }

    unsafe fn msg_size(recv: *mut c_void, selector: *const c_void) -> CGSize {
        unsafe {
            type Func = unsafe extern "C" fn(*mut c_void, *const c_void) -> CGSize;
            let func: Func = std::mem::transmute(objc_msgSend as *const ());
            func(recv, selector)
        }
    }

    unsafe fn msg_cmtime(recv: *mut c_void, selector: *const c_void) -> CMTime {
        unsafe {
            type Func = unsafe extern "C" fn(*mut c_void, *const c_void) -> CMTime;
            #[cfg(target_arch = "aarch64")]
            let func: Func = std::mem::transmute(objc_msgSend as *const ());
            #[cfg(target_arch = "x86_64")]
            let func: Func = std::mem::transmute(objc_msgSend_stret as *const ());
            func(recv, selector)
        }
    }

    unsafe fn msg_transform(recv: *mut c_void, selector: *const c_void) -> CGAffineTransform {
        unsafe {
            type Func = unsafe extern "C" fn(*mut c_void, *const c_void) -> CGAffineTransform;
            #[cfg(target_arch = "aarch64")]
            let func: Func = std::mem::transmute(objc_msgSend as *const ());
            #[cfg(target_arch = "x86_64")]
            let func: Func = std::mem::transmute(objc_msgSend_stret as *const ());
            func(recv, selector)
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use tokio_util::sync::CancellationToken;

    use crate::files::{
        format_byte_size, preview_path, preview_path_page, preview_path_page_async,
    };

    use super::header_dimensions;

    #[test]
    fn direct_png_preview_keeps_the_file_and_reads_pixels() {
        let root = tempfile::tempdir().unwrap();
        let png = root.path().join("frame.png");
        std::fs::write(&png, sample_png(32, 16)).unwrap();
        let preview = preview_path(&png);
        assert_eq!(preview.kind, "image");
        assert_eq!(preview.image_path, png.to_string_lossy());
        assert_eq!((preview.width, preview.height), (32, 16));
        assert!(preview.summary.starts_with("PNG image · 32 × 16 · "));
        assert_eq!(preview.page, 0);
        assert_eq!(preview.page_count, 0);
        assert_eq!(preview.duration_ms, 0);
        assert!(preview.entries.is_empty());
    }

    #[test]
    fn raster_headers_report_size_without_a_full_decode() {
        let png = sample_png(32, 16);
        assert_eq!(header_dimensions(&png), Some((32, 16)));
        let jpeg = [
            0xff, 0xd8, 0xff, 0xc0, 0x00, 0x0b, 0x08, 0x00, 0x10, 0x00, 0x20, 0x01, 0x01, 0x11,
            0x00, 0xff, 0xd9,
        ];
        assert_eq!(header_dimensions(&jpeg), Some((32, 16)));
        let mut gif = b"GIF89a".to_vec();
        gif.extend_from_slice(&2u16.to_le_bytes());
        gif.extend_from_slice(&3u16.to_le_bytes());
        assert_eq!(header_dimensions(&gif), Some((2, 3)));
        let mut bmp = vec![0_u8; 26];
        bmp[..2].copy_from_slice(b"BM");
        bmp[14..18].copy_from_slice(&40u32.to_le_bytes());
        bmp[18..22].copy_from_slice(&8i32.to_le_bytes());
        bmp[22..26].copy_from_slice(&(-4i32).to_le_bytes());
        assert_eq!(header_dimensions(&bmp), Some((8, 4)));
        let mut webp = b"RIFF".to_vec();
        webp.extend_from_slice(&32u32.to_le_bytes());
        webp.extend_from_slice(b"WEBPVP8X");
        webp.extend_from_slice(&10u32.to_le_bytes());
        webp.extend_from_slice(&[0, 0, 0, 0, 31, 0, 0, 15, 0, 0]);
        assert_eq!(header_dimensions(&webp), Some((32, 16)));
    }

    #[test]
    fn legacy_preview_json_defaults_the_new_fields() {
        let json = r#"{"path":"a","name":"b","kind":"code","language":"rust","summary":"s","markdown":"m","entries":[],"truncated":false}"#;
        let preview: crate::files::FilePreview = serde_json::from_str(json).unwrap();
        assert_eq!(preview.image_path, "");
        assert_eq!(preview.width, 0);
        assert_eq!(preview.height, 0);
        assert_eq!(preview.page, 0);
        assert_eq!(preview.page_count, 0);
        assert_eq!(preview.duration_ms, 0);
        assert_eq!(preview.kind, "code");
    }

    #[tokio::test]
    async fn cancelled_page_preview_returns_none() {
        let root = tempfile::tempdir().unwrap();
        let png = root.path().join("frame.png");
        std::fs::write(&png, sample_png(2, 2)).unwrap();
        let cancel = CancellationToken::new();
        let preview = preview_path_page_async(png.clone(), 1, cancel)
            .await
            .expect("png preview");
        assert_eq!(preview.width, 2);
        let cancel = CancellationToken::new();
        cancel.cancel();
        assert!(preview_path_page_async(png, 1, cancel).await.is_none());
    }

    #[test]
    fn zip_preview_lists_utf8_names_and_rejects_other_archives() {
        let root = tempfile::tempdir().unwrap();
        let plan = "计划内容".as_bytes();
        let readme = b"hello";
        let nested = b"a";
        let zip_bytes = build_zip(&[
            Stored {
                name: "中文文档/",
                data: b"",
                encrypted: false,
            },
            Stored {
                name: "中文文档/项目计划.txt",
                data: plan,
                encrypted: false,
            },
            Stored {
                name: "readme.txt",
                data: readme,
                encrypted: false,
            },
            Stored {
                name: "notes/a.txt",
                data: nested,
                encrypted: false,
            },
        ]);
        let zip_path = root.path().join("docs.zip");
        std::fs::write(&zip_path, &zip_bytes).unwrap();
        let preview = preview_path(&zip_path);
        assert_eq!(preview.kind, "archive");
        assert_eq!(preview.language, "zip");
        assert!(!preview.truncated);
        assert_eq!(preview.page, 0);
        let names: Vec<_> = preview
            .entries
            .iter()
            .map(|entry| entry.name.as_str())
            .collect();
        assert_eq!(
            names,
            vec!["notes", "中文文档", "a.txt", "readme.txt", "项目计划.txt"]
        );
        assert!(preview.entries[0].is_dir && preview.entries[1].is_dir);
        assert_eq!(preview.entries[1].meta, "Folder");
        assert_eq!(preview.entries[4].path, "中文文档/项目计划.txt");
        assert_eq!(preview.entries[4].meta, format_byte_size(plan.len() as u64));
        assert_eq!(preview.entries[2].path, "notes/a.txt");
        let uncompressed = (plan.len() + readme.len() + nested.len()) as u64;
        assert_eq!(
            preview.summary,
            format!(
                "5 items · {} uncompressed · {} archive",
                format_byte_size(uncompressed),
                format_byte_size(zip_bytes.len() as u64)
            )
        );

        let names: Vec<String> = (0..61)
            .map(|index| format!("item-{index:02}.txt"))
            .collect();
        let many: Vec<Stored<'_>> = names
            .iter()
            .map(|name| Stored {
                name,
                data: b"x",
                encrypted: false,
            })
            .collect();
        let many_path = root.path().join("many.zip");
        std::fs::write(&many_path, build_zip(&many)).unwrap();
        let many_preview = preview_path(&many_path);
        assert_eq!(many_preview.kind, "archive");
        assert!(many_preview.truncated);
        assert_eq!(many_preview.entries.len(), 60);
        assert_eq!(many_preview.entries[0].name, "item-00.txt");
        assert!(
            many_preview
                .entries
                .iter()
                .all(|entry| entry.name != "item-60.txt")
        );
        assert!(many_preview.summary.starts_with("61 items · "));

        let bad = root.path().join("broken.zip");
        std::fs::write(&bad, b"PK\x03\x04not-a-zip").unwrap();
        let bad_preview = preview_path(&bad);
        assert_eq!(bad_preview.kind, "binary");
        assert!(bad_preview.summary.starts_with("Binary file"));

        let encrypted = root.path().join("secret.zip");
        std::fs::write(
            &encrypted,
            build_zip(&[Stored {
                name: "secret.txt",
                data: b"hidden",
                encrypted: true,
            }]),
        )
        .unwrap();
        assert_eq!(preview_path(&encrypted).kind, "binary");

        for name in ["notes.tar", "notes.tar.gz", "notes.tgz"] {
            let archive = root.path().join(name);
            std::fs::write(&archive, &zip_bytes).unwrap();
            assert_ne!(preview_path(&archive).kind, "archive", "{name}");
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn pdf_pages_render_distinct_cached_pngs() {
        let root = tempfile::tempdir().unwrap();
        let pdf = root.path().join("two-pages.pdf");
        std::fs::write(&pdf, two_page_pdf()).unwrap();
        let first = preview_path_page(&pdf, 1);
        assert_eq!(first.kind, "pdf", "{}", first.summary);
        assert_eq!(first.page, 1);
        assert_eq!(first.page_count, 2);
        assert!(first.summary.starts_with("PDF document · Page 1 / 2 · "));
        let first_bytes = std::fs::read(&first.image_path).expect("page 1 png");
        assert!(first_bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
        assert!(first.width > 0 && first.height > 0);
        assert!(first.image_path.contains("/spark/previews/"));

        let second = preview_path_page(&pdf, 2);
        assert_eq!(second.page, 2);
        assert_eq!(second.page_count, 2);
        assert_ne!(second.image_path, first.image_path);
        let second_bytes = std::fs::read(&second.image_path).expect("page 2 png");
        assert!(second_bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
        assert_ne!(first_bytes, second_bytes);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn quicklook_renders_svg_or_rtf_and_hits_the_cache() {
        let root = tempfile::tempdir().unwrap();
        let svg = root.path().join("mark.svg");
        std::fs::write(
            &svg,
            br#"<?xml version="1.0" encoding="UTF-8"?>
<svg xmlns="http://www.w3.org/2000/svg" width="64" height="40" viewBox="0 0 64 40">
  <rect width="64" height="40" fill="orange"/>
  <circle cx="20" cy="20" r="10" fill="navy"/>
</svg>"#,
        )
        .unwrap();
        let rtf = root.path().join("note.rtf");
        std::fs::write(
            &rtf,
            br#"{\rtf1\ansi\deff0{\fonttbl{\f0 Helvetica;}}\f0\fs48 Hello Spark preview\par}"#,
        )
        .unwrap();
        let rendered = cache_hit_preview(&svg, "image") || cache_hit_preview(&rtf, "quicklook");
        assert!(rendered, "Quick Look should render an SVG or RTF thumbnail");
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn wav_preview_reads_duration_from_avfoundation() {
        let root = tempfile::tempdir().unwrap();
        let wav = root.path().join("tone.wav");
        std::fs::write(&wav, wav_silence(8_000, 1)).unwrap();
        let preview = preview_path(&wav);
        assert_eq!(preview.kind, "audio", "{}", preview.summary);
        assert!(preview.summary.starts_with("WAV audio · "));
        assert!(
            (900..1_100).contains(&preview.duration_ms),
            "duration {} summary {}",
            preview.duration_ms,
            preview.summary
        );
    }

    #[cfg(target_os = "macos")]
    fn cache_hit_preview(path: &std::path::Path, kind: &str) -> bool {
        let first = preview_path(path);
        if first.kind != kind || first.image_path.is_empty() {
            return false;
        }
        let image = PathBuf::from(&first.image_path);
        let bytes = std::fs::read(&image).unwrap_or_default();
        if !bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
            return false;
        }
        std::fs::write(&image, b"CACHE-HIT").unwrap();
        let second = preview_path(path);
        assert_eq!(second.image_path, first.image_path);
        assert_eq!(std::fs::read(&image).unwrap(), b"CACHE-HIT");
        true
    }

    struct Stored<'a> {
        name: &'a str,
        data: &'a [u8],
        encrypted: bool,
    }

    fn build_zip(entries: &[Stored<'_>]) -> Vec<u8> {
        let mut local = Vec::new();
        let mut central = Vec::new();
        for entry in entries {
            let name = entry.name.as_bytes();
            let crc = crc32(entry.data);
            let flags = 0x0800u16 | u16::from(entry.encrypted);
            let offset = local.len() as u32;
            let size = entry.data.len() as u32;
            local.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
            local.extend_from_slice(&20u16.to_le_bytes());
            local.extend_from_slice(&flags.to_le_bytes());
            local.extend_from_slice(&0u16.to_le_bytes());
            local.extend_from_slice(&0u16.to_le_bytes());
            local.extend_from_slice(&0u16.to_le_bytes());
            local.extend_from_slice(&crc.to_le_bytes());
            local.extend_from_slice(&size.to_le_bytes());
            local.extend_from_slice(&size.to_le_bytes());
            local.extend_from_slice(&(name.len() as u16).to_le_bytes());
            local.extend_from_slice(&0u16.to_le_bytes());
            local.extend_from_slice(name);
            local.extend_from_slice(entry.data);

            central.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
            central.extend_from_slice(&0x0314u16.to_le_bytes());
            central.extend_from_slice(&20u16.to_le_bytes());
            central.extend_from_slice(&flags.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&crc.to_le_bytes());
            central.extend_from_slice(&size.to_le_bytes());
            central.extend_from_slice(&size.to_le_bytes());
            central.extend_from_slice(&(name.len() as u16).to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            let external = if entry.name.ends_with('/') {
                (0o040755u32 << 16) | 0x10
            } else {
                0o100644u32 << 16
            };
            central.extend_from_slice(&external.to_le_bytes());
            central.extend_from_slice(&offset.to_le_bytes());
            central.extend_from_slice(name);
        }
        let cd_offset = local.len() as u32;
        let cd_size = central.len() as u32;
        let mut out = local;
        out.extend_from_slice(&central);
        out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        let count = entries.len() as u16;
        out.extend_from_slice(&count.to_le_bytes());
        out.extend_from_slice(&count.to_le_bytes());
        out.extend_from_slice(&cd_size.to_le_bytes());
        out.extend_from_slice(&cd_offset.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out
    }

    fn crc32(data: &[u8]) -> u32 {
        let mut crc = 0xffff_ffffu32;
        for byte in data {
            crc ^= u32::from(*byte);
            for _ in 0..8 {
                let mask = (crc & 1).wrapping_neg();
                crc = (crc >> 1) ^ (0xedb8_8320 & mask);
            }
        }
        !crc
    }

    fn sample_png(width: u32, height: u32) -> Vec<u8> {
        let mut raw = Vec::new();
        for _ in 0..height {
            raw.extend_from_slice(&[0]);
            for _ in 0..width {
                raw.extend_from_slice(&[0x20, 0x80, 0xf0]);
            }
        }
        let mut ihdr = Vec::new();
        ihdr.extend_from_slice(&width.to_be_bytes());
        ihdr.extend_from_slice(&height.to_be_bytes());
        ihdr.extend_from_slice(&[8, 2, 0, 0, 0]);
        let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
        push_chunk(&mut png, b"IHDR", &ihdr);
        push_chunk(&mut png, b"IDAT", &zlib_store(&raw));
        push_chunk(&mut png, b"IEND", &[]);
        png
    }

    fn push_chunk(out: &mut Vec<u8>, tag: &[u8], data: &[u8]) {
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        let start = out.len();
        out.extend_from_slice(tag);
        out.extend_from_slice(data);
        out.extend_from_slice(&crc32(&out[start..]).to_be_bytes());
    }

    fn zlib_store(data: &[u8]) -> Vec<u8> {
        let mut out = vec![0x78, 0x01];
        let mut index = 0usize;
        if data.is_empty() {
            out.extend_from_slice(&[1, 0, 0, 0xff, 0xff]);
        }
        while index < data.len() {
            let end = (index + 65_535).min(data.len());
            let chunk = &data[index..end];
            let last = u8::from(end == data.len());
            out.push(last);
            let len = chunk.len() as u16;
            out.extend_from_slice(&len.to_le_bytes());
            out.extend_from_slice(&(!len).to_le_bytes());
            out.extend_from_slice(chunk);
            index = end;
        }
        out.extend_from_slice(&adler32(data).to_be_bytes());
        out
    }

    fn adler32(data: &[u8]) -> u32 {
        let mut a = 1u32;
        let mut b = 0u32;
        for byte in data {
            a = (a + u32::from(*byte)) % 65_521;
            b = (b + a) % 65_521;
        }
        (b << 16) | a
    }

    #[cfg(target_os = "macos")]
    fn two_page_pdf() -> Vec<u8> {
        let page1 = b"0.15 0.35 0.85 rg\n0 0 180 180 re f\n";
        let page2 = b"0.90 0.15 0.10 rg\n0 0 280 70 re f\n";
        let objects = [
            b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
            b"<< /Type /Pages /Count 2 /Kids [3 0 R 4 0 R] >>".to_vec(),
            b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 200] /Contents 5 0 R /Resources << >> >>"
                .to_vec(),
            b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 320 140] /Contents 6 0 R /Resources << >> >>"
                .to_vec(),
            stream_object(page1),
            stream_object(page2),
        ];
        let mut body = b"%PDF-1.4\n%\x80\x80\x80\x80\n".to_vec();
        let mut offsets = Vec::new();
        for (index, object) in objects.iter().enumerate() {
            offsets.push(body.len());
            body.extend_from_slice(format!("{} 0 obj\n", index + 1).as_bytes());
            body.extend_from_slice(object);
            body.extend_from_slice(b"\nendobj\n");
        }
        let xref = body.len();
        body.extend_from_slice(format!("xref\n0 {}\n", objects.len() + 1).as_bytes());
        body.extend_from_slice(b"0000000000 65535 f \n");
        for offset in offsets {
            body.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
        }
        body.extend_from_slice(
            format!(
                "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
                objects.len() + 1
            )
            .as_bytes(),
        );
        body
    }

    #[cfg(target_os = "macos")]
    fn stream_object(content: &[u8]) -> Vec<u8> {
        let mut object = format!("<< /Length {} >>\nstream\n", content.len()).into_bytes();
        object.extend_from_slice(content);
        object.extend_from_slice(b"endstream");
        object
    }

    #[cfg(target_os = "macos")]
    fn wav_silence(sample_rate: u32, seconds: u32) -> Vec<u8> {
        let data_len = sample_rate * seconds * 2;
        let mut out = Vec::new();
        out.extend_from_slice(b"RIFF");
        out.extend_from_slice(&(36 + data_len).to_le_bytes());
        out.extend_from_slice(b"WAVEfmt ");
        out.extend_from_slice(&16u32.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&sample_rate.to_le_bytes());
        out.extend_from_slice(&(sample_rate * 2).to_le_bytes());
        out.extend_from_slice(&2u16.to_le_bytes());
        out.extend_from_slice(&16u16.to_le_bytes());
        out.extend_from_slice(b"data");
        out.extend_from_slice(&data_len.to_le_bytes());
        out.resize(out.len() + data_len as usize, 0);
        out
    }
}
