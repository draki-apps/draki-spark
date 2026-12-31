//! Rich file previews: rasters, fonts, PDF pages, Office text, media, and ZIP listings.
//!
//! macOS can render with ImageIO, PDFKit, AVFoundation, and QuickLookThumbnailing. Linux and
//! Windows use pure Rust (`image`, `ab_glyph`, `ttf-parser`, `flate2`) plus optional system
//! tools (`pdftoppm`, `mutool`, `pdftotext`, `ffprobe`, `ffmpeg`). ZIP central directories are
//! parsed in pure Rust with entry, ratio, and decompression caps.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
#[cfg(not(target_os = "macos"))]
use std::process::{Command, Stdio};
#[cfg(not(target_os = "macos"))]
use std::time::Instant;
use std::time::{Duration, UNIX_EPOCH};

use ab_glyph::{Font, ScaleFont};

use crate::files::{FilePreview, PreviewDirEntry, format_byte_size};

const MAX_ARCHIVE_ENTRIES: usize = 60;
const EOCD_SCAN: u64 = 64 * 1024 + 22;
const MAX_CENTRAL_DIRECTORY: u64 = 4 * 1024 * 1024;
const MAX_PARSED_ZIP_ENTRIES: usize = 4_096;
const MAX_DIRECT_IMAGE_BYTES: u64 = 32 * 1024 * 1024;
const MAX_IMAGE_PIXELS: u64 = 64_000_000;
const MAX_FONT_BYTES: u64 = 64 * 1024 * 1024;
const MAX_OFFICE_ARCHIVE_BYTES: u64 = 32 * 1024 * 1024;
const MAX_OFFICE_XML_ENTRY_BYTES: u64 = 4 * 1024 * 1024;
const MAX_OFFICE_TOTAL_DECOMPRESSED: u64 = 8 * 1024 * 1024;
const MAX_OFFICE_ENTRIES: usize = 2_000;
const MAX_OFFICE_MARKDOWN: usize = 16 * 1024;
const MAX_PDF_BYTES: u64 = 256 * 1024 * 1024;
const ZIP_BOMB_UNCOMPRESSED: u64 = 64 * 1024 * 1024;
const ZIP_BOMB_ABSOLUTE: u64 = 4 * 1024 * 1024 * 1024;
const ZIP_BOMB_RATIO: u64 = 100;
const RENDER_TIMEOUT: Duration = Duration::from_secs(3);
#[cfg(not(target_os = "macos"))]
const PROBE_TIMEOUT: Duration = Duration::from_secs(2);
const SVG_PREFIX: usize = 16 * 1024;
const PREVIEW_EDGE: u32 = 1024;
const FONT_CARD_WIDTH: u32 = 1024;
const FONT_CARD_HEIGHT: u32 = 720;

enum RichKind {
    Raster(&'static str),
    Decoded(&'static str),
    Svg,
    Font,
    Pdf,
    Office,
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
        RichKind::Decoded(label) => {
            preview_decoded_image(path, display_path, name, total_bytes, label)
        }
        RichKind::Svg => preview_svg(path, display_path, name, total_bytes),
        RichKind::Font => preview_font(path, display_path, name, total_bytes),
        RichKind::Pdf => preview_pdf(path, display_path, name, total_bytes, page),
        RichKind::Office => preview_office(path, display_path, name, total_bytes),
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
        "tiff" | "tif" => RichKind::Decoded("TIFF"),
        "ico" => RichKind::Decoded("ICO"),
        "tga" => RichKind::Decoded("TGA"),
        "svg" => RichKind::Svg,
        "ttf" | "otf" | "ttc" => RichKind::Font,
        "pdf" => RichKind::Pdf,
        "docx" | "pptx" | "xlsx" | "odt" | "epub" => RichKind::Office,
        "heic" | "heif" | "avif" | "psd" | "icns" => RichKind::QlImage,
        "doc" | "xls" | "ppt" | "pages" | "numbers" | "key" | "rtf" | "usdz" | "woff" | "woff2" => {
            RichKind::QlOther
        }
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
    if !image_is_inline_safe(total_bytes, width, height) {
        return image_too_large(path, display_path, name, total_bytes, width, height);
    }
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
    if total_bytes > MAX_PDF_BYTES {
        return Some(pdf_oversize_preview(display_path, name, total_bytes));
    }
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
    #[cfg(not(target_os = "macos"))]
    {
        Some(preview_pdf_portable(
            path,
            display_path,
            name,
            total_bytes,
            page,
        ))
    }
    #[cfg(target_os = "macos")]
    {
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
    let (mut duration_ms, mut width, mut height) = platform_media(path).unwrap_or((0, 0, 0));
    if duration_ms == 0
        && extension(path) == "wav"
        && let Some(ms) = wav_file_duration(path)
    {
        duration_ms = ms;
    }
    let cached = cached_media_image(path, video);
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
            let truncated = total > MAX_ARCHIVE_ENTRIES || listing.entry_count_capped;
            let summary = zip_summary(&listing, total_bytes);
            let mut entries = listing.entries;
            entries.truncate(MAX_ARCHIVE_ENTRIES);
            FilePreview {
                path: display_path,
                name,
                kind: "archive".to_string(),
                language: "zip".to_string(),
                summary,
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
    #[cfg(target_os = "macos")]
    if let Some(size) = platform_image_size(path)
        && size.0 > 0
        && size.1 > 0
    {
        return Some(size);
    }
    #[cfg(not(target_os = "macos"))]
    if let Some(size) = image::image_dimensions(path)
        .ok()
        .and_then(|(width, height)| positive_size(width, height))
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
    compressed: u64,
    entry_count_capped: bool,
}

struct ZipItem {
    name: String,
    path: String,
    is_dir: bool,
    size: u64,
    compressed: u64,
}

struct CentralDirectory {
    bytes: Vec<u8>,
    expected_entries: u64,
}

fn read_zip_listing(path: &Path) -> Result<ZipListing, ()> {
    let central = read_central_directory(path)?;
    parse_central_directory(&central.bytes, central.expected_entries)
}

fn read_central_directory(path: &Path) -> Result<CentralDirectory, ()> {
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

fn zip_item(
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
        if let Some(item) = zip_item(&format!("{parent}/"), 0, 0x10, 0, 0) {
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

fn zip64_sizes(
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

#[cfg(test)]
thread_local! {
    static PREVIEW_CACHE_DIR_OVERRIDE: std::cell::RefCell<Option<PathBuf>> =
        const { std::cell::RefCell::new(None) };
}

/// Points preview caching at a test directory and restores the previous override on drop.
#[cfg(test)]
struct PreviewCacheDirGuard {
    previous: Option<PathBuf>,
}

#[cfg(test)]
impl PreviewCacheDirGuard {
    fn set(dir: PathBuf) -> Self {
        let _ = std::fs::create_dir_all(&dir);
        let previous = PREVIEW_CACHE_DIR_OVERRIDE.with(|slot| slot.borrow_mut().replace(dir));
        Self { previous }
    }
}

#[cfg(test)]
impl Drop for PreviewCacheDirGuard {
    fn drop(&mut self) {
        let previous = self.previous.take();
        PREVIEW_CACHE_DIR_OVERRIDE.with(|slot| {
            *slot.borrow_mut() = previous;
        });
    }
}

fn cache_dir() -> PathBuf {
    let dir = preview_cache_dir();
    let _ = std::fs::create_dir_all(&dir);
    dir
}

#[cfg(test)]
fn preview_cache_dir() -> PathBuf {
    PREVIEW_CACHE_DIR_OVERRIDE
        .with(|slot| slot.borrow().clone())
        .unwrap_or_else(fallback_preview_cache_dir)
}

#[cfg(test)]
fn fallback_preview_cache_dir() -> PathBuf {
    use std::sync::OnceLock;
    static FALLBACK: OnceLock<tempfile::TempDir> = OnceLock::new();
    FALLBACK
        .get_or_init(|| tempfile::tempdir().expect("preview cache tempdir"))
        .path()
        .join("spark")
        .join("previews")
}

#[cfg(not(test))]
fn preview_cache_dir() -> PathBuf {
    dirs::cache_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("spark")
        .join("previews")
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

#[cfg(target_os = "macos")]
fn platform_image_size(path: &Path) -> Option<(u32, u32)> {
    macos::image_size(path)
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
        ffprobe_media(path)
    }
}

fn image_is_inline_safe(total_bytes: u64, width: u32, height: u32) -> bool {
    if total_bytes > MAX_DIRECT_IMAGE_BYTES {
        return false;
    }
    if width == 0 || height == 0 {
        return true;
    }
    match u64::from(width).checked_mul(u64::from(height)) {
        Some(pixels) => pixels <= MAX_IMAGE_PIXELS,
        None => false,
    }
}

fn image_too_large(
    path: &Path,
    display_path: String,
    name: String,
    total_bytes: u64,
    width: u32,
    height: u32,
) -> FilePreview {
    let size = format_byte_size(total_bytes);
    let detail = if width > 0 && height > 0 {
        format!("{width}×{height}, {size}")
    } else {
        format!("unknown, {size}")
    };
    FilePreview {
        path: display_path,
        name,
        kind: "binary".to_string(),
        language: extension(path),
        summary: format!("Image too large for inline preview ({detail})"),
        ..FilePreview::default()
    }
}

fn preview_decoded_image(
    path: &Path,
    display_path: String,
    name: String,
    total_bytes: u64,
    label: &str,
) -> Option<FilePreview> {
    let (width, height) = image_pixel_size(path).unwrap_or((0, 0));
    if !image_is_inline_safe(total_bytes, width, height) {
        return Some(image_too_large(
            path,
            display_path,
            name,
            total_bytes,
            width,
            height,
        ));
    }
    if width == 0 || height == 0 {
        return None;
    }
    #[cfg(target_os = "macos")]
    if let Some(image) = cached_render(path, 0, || platform_quicklook(path)) {
        let (thumb_w, thumb_h) = png_file_dimensions(&image).unwrap_or((width, height));
        return Some(image_file_preview(
            display_path,
            name,
            extension(path),
            image_summary(label, width, height, total_bytes),
            image.to_string_lossy().into_owned(),
            thumb_w,
            thumb_h,
        ));
    }
    let rendered = cached_render(path, 0, || decode_image_png(path))?;
    let (thumb_w, thumb_h) = png_file_dimensions(&rendered).unwrap_or((width, height));
    Some(image_file_preview(
        display_path,
        name,
        extension(path),
        image_summary(label, width, height, total_bytes),
        rendered.to_string_lossy().into_owned(),
        thumb_w,
        thumb_h,
    ))
}

fn decode_image_png(path: &Path) -> Option<Vec<u8>> {
    let decoded = image::open(path).ok()?;
    let fitted = fit_preview_edge(decoded);
    encode_png(&fitted)
}

fn fit_preview_edge(image: image::DynamicImage) -> image::DynamicImage {
    let width = image.width();
    let height = image.height();
    let edge = width.max(height);
    if edge <= PREVIEW_EDGE {
        return image;
    }
    let scale = f64::from(PREVIEW_EDGE) / f64::from(edge);
    let target_w = (f64::from(width) * scale)
        .round()
        .clamp(1.0, f64::from(PREVIEW_EDGE)) as u32;
    let target_h = (f64::from(height) * scale)
        .round()
        .clamp(1.0, f64::from(PREVIEW_EDGE)) as u32;
    image.resize(target_w, target_h, image::imageops::FilterType::Triangle)
}

fn encode_png(image: &image::DynamicImage) -> Option<Vec<u8>> {
    let mut cursor = std::io::Cursor::new(Vec::new());
    image.write_to(&mut cursor, image::ImageFormat::Png).ok()?;
    Some(cursor.into_inner())
}

fn image_file_preview(
    display_path: String,
    name: String,
    language: String,
    summary: String,
    image_path: String,
    width: u32,
    height: u32,
) -> FilePreview {
    FilePreview {
        path: display_path,
        name,
        kind: "image".to_string(),
        language,
        summary,
        image_path,
        width,
        height,
        ..FilePreview::default()
    }
}

fn preview_svg(
    path: &Path,
    display_path: String,
    name: String,
    total_bytes: u64,
) -> Option<FilePreview> {
    let prefix = read_prefix(path, SVG_PREFIX).unwrap_or_default();
    svg_tag_body(std::str::from_utf8(&prefix).ok()?)?;
    let (width, height) = svg_dimensions(&prefix).unwrap_or((0, 0));
    if !image_is_inline_safe(total_bytes, width, height) {
        return Some(image_too_large(
            path,
            display_path,
            name,
            total_bytes,
            width,
            height,
        ));
    }
    #[cfg(target_os = "macos")]
    if let Some(image) = cached_render(path, 0, || platform_quicklook(path)) {
        let (thumb_w, thumb_h) = png_file_dimensions(&image).unwrap_or((width, height));
        return Some(image_file_preview(
            display_path,
            name,
            "svg".to_string(),
            image_summary("SVG", width, height, total_bytes),
            image.to_string_lossy().into_owned(),
            thumb_w,
            thumb_h,
        ));
    }
    Some(image_file_preview(
        display_path.clone(),
        name,
        "svg".to_string(),
        image_summary("SVG", width, height, total_bytes),
        display_path,
        width,
        height,
    ))
}

fn svg_dimensions(data: &[u8]) -> Option<(u32, u32)> {
    let text = std::str::from_utf8(data).ok()?;
    let tag = svg_tag_body(text)?;
    let width = svg_attr(&tag, "width").and_then(parse_svg_length);
    let height = svg_attr(&tag, "height").and_then(parse_svg_length);
    if let (Some(width), Some(height)) = (width, height) {
        return positive_size(width, height);
    }
    svg_attr(&tag, "viewbox").and_then(parse_view_box)
}

fn svg_tag_body(text: &str) -> Option<String> {
    let lower = text.to_ascii_lowercase();
    let mut offset = 0usize;
    while let Some(relative) = lower[offset..].find("<svg") {
        let index = offset + relative;
        let after = index + 4;
        let boundary = lower.as_bytes().get(after).copied().unwrap_or(b' ');
        if boundary.is_ascii_alphanumeric()
            || boundary == b':'
            || boundary == b'-'
            || boundary == b'_'
        {
            offset = after;
            continue;
        }
        let end_relative = lower[after..].find('>')?;
        return Some(text[index + 4..after + end_relative].to_string());
    }
    None
}

fn svg_attr<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let lower = tag.to_ascii_lowercase();
    let key = name.to_ascii_lowercase();
    let mut search_from = 0usize;
    while search_from < lower.len() {
        let relative = lower[search_from..].find(&key)?;
        let index = search_from + relative;
        let before = if index == 0 {
            b' '
        } else {
            lower.as_bytes()[index - 1]
        };
        let after_name = index + key.len();
        let next = lower.as_bytes().get(after_name).copied().unwrap_or(0);
        if (before.is_ascii_whitespace() || before == b'<') && next == b'=' {
            return unquote_attr(&tag[after_name + 1..]);
        }
        search_from = after_name.max(search_from + 1);
    }
    None
}

fn unquote_attr(value: &str) -> Option<&str> {
    let value = value.trim_start();
    let mut chars = value.chars();
    let first = chars.next()?;
    if first == '"' || first == '\'' {
        let rest = &value[first.len_utf8()..];
        let end = rest.find(first)?;
        Some(&rest[..end])
    } else {
        let end = value
            .find(|ch: char| ch.is_ascii_whitespace() || ch == '/' || ch == '>')
            .unwrap_or(value.len());
        (!value[..end].is_empty()).then_some(&value[..end])
    }
}

fn parse_svg_length(raw: &str) -> Option<u32> {
    let raw = raw.trim();
    if raw.is_empty() || raw.contains('%') {
        return None;
    }
    let raw = raw.strip_suffix("px").unwrap_or(raw).trim();
    if raw
        .chars()
        .any(|ch| !(ch.is_ascii_digit() || ch == '.' || ch == '+' || ch == '-'))
    {
        return None;
    }
    let value: f64 = raw.parse().ok()?;
    if !value.is_finite() || value <= 0.0 || value >= f64::from(u32::MAX) {
        return None;
    }
    let rounded = value.round();
    if rounded < 1.0 {
        return None;
    }
    u32::try_from(rounded as u64).ok()
}

fn parse_view_box(raw: &str) -> Option<(u32, u32)> {
    let parts: Vec<&str> = raw
        .split(|ch: char| ch.is_whitespace() || ch == ',' || ch == ';')
        .filter(|part| !part.is_empty())
        .collect();
    if parts.len() != 4 {
        return None;
    }
    positive_size(parse_svg_length(parts[2])?, parse_svg_length(parts[3])?)
}

struct FontMeta {
    family: String,
    style: String,
    glyphs: u16,
    units_per_em: u16,
    variable: bool,
    format: &'static str,
}

fn preview_font(
    path: &Path,
    display_path: String,
    name: String,
    total_bytes: u64,
) -> Option<FilePreview> {
    let ext = extension(path);
    if total_bytes > MAX_FONT_BYTES {
        return Some(FilePreview {
            path: display_path,
            name,
            kind: "binary".to_string(),
            language: ext,
            summary: format!(
                "TrueType/OpenType Font · too large for inline preview · {}",
                format_byte_size(total_bytes)
            ),
            ..FilePreview::default()
        });
    }
    let bytes = std::fs::read(path).ok()?;
    let face = ttf_parser::Face::parse(&bytes, 0).ok()?;
    let meta = font_meta(&face, path, &ext);
    let summary = font_summary(&meta, total_bytes);
    let markdown = font_markdown(&meta, total_bytes);
    let Some(image) = cached_render(path, 0, || render_font_card(&bytes, &meta)) else {
        return Some(FilePreview {
            path: display_path,
            name,
            kind: "binary".to_string(),
            language: ext,
            summary,
            markdown,
            ..FilePreview::default()
        });
    };
    let (width, height) =
        png_file_dimensions(&image).unwrap_or((FONT_CARD_WIDTH, FONT_CARD_HEIGHT));
    Some(FilePreview {
        path: display_path,
        name,
        kind: "image".to_string(),
        language: ext,
        summary,
        markdown,
        image_path: image.to_string_lossy().into_owned(),
        width,
        height,
        ..FilePreview::default()
    })
}

fn font_meta(face: &ttf_parser::Face<'_>, path: &Path, ext: &str) -> FontMeta {
    let stem = path
        .file_stem()
        .and_then(|value| value.to_str())
        .filter(|value| !value.is_empty())
        .unwrap_or("Font")
        .to_string();
    let family = font_name(face, 16)
        .or_else(|| font_name(face, 1))
        .unwrap_or(stem);
    let style = font_name(face, 17)
        .or_else(|| font_name(face, 2))
        .unwrap_or_else(|| "Regular".to_string());
    FontMeta {
        family,
        style,
        glyphs: face.number_of_glyphs(),
        units_per_em: face.units_per_em(),
        variable: face.is_variable(),
        format: match ext {
            "otf" => "OpenType",
            "ttc" => "TrueType Collection",
            _ => "TrueType",
        },
    }
}

fn font_name(face: &ttf_parser::Face<'_>, id: u16) -> Option<String> {
    let mut fallback = None;
    for record in face.names() {
        if record.name_id != id {
            continue;
        }
        let value = clean_name(&record.to_string()?);
        if value.is_empty() {
            continue;
        }
        let english = matches!(
            (record.platform_id, record.language_id),
            (ttf_parser::PlatformId::Windows, 0x0409) | (ttf_parser::PlatformId::Macintosh, 0)
        );
        if english {
            return Some(value);
        }
        if fallback.is_none() {
            fallback = Some(value);
        }
    }
    fallback
}

fn clean_name(value: &str) -> String {
    value.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn font_summary(meta: &FontMeta, total_bytes: u64) -> String {
    let identity = format!("{} {}", meta.family, meta.style);
    let identity = identity.split_whitespace().collect::<Vec<_>>().join(" ");
    format!(
        "TrueType/OpenType Font · {identity} · {} glyphs · {}",
        meta.glyphs,
        format_byte_size(total_bytes)
    )
}

fn font_markdown(meta: &FontMeta, total_bytes: u64) -> String {
    let variable = if meta.variable { "yes" } else { "no" };
    format!(
        "# {}\n\n- **Style:** {}\n- **Glyphs:** {}\n- **Units per em:** {}\n- **Variable:** {variable}\n- **Format:** {}\n- **Size:** {}\n",
        meta.family,
        meta.style,
        meta.glyphs,
        meta.units_per_em,
        meta.format,
        format_byte_size(total_bytes)
    )
}

fn render_font_card(bytes: &[u8], meta: &FontMeta) -> Option<Vec<u8>> {
    let font = ab_glyph::FontRef::try_from_slice(bytes).ok()?;
    let mut canvas = image::RgbaImage::from_pixel(
        FONT_CARD_WIDTH,
        FONT_CARD_HEIGHT,
        image::Rgba([0xF8, 0xFA, 0xFC, 0xFF]),
    );
    let margin = 64.0f32;
    let max_x = FONT_CARD_WIDTH as f32 - margin;
    let mut top = 58.0f32;
    let header = if meta.family.is_empty() {
        "Font Specimen".to_string()
    } else {
        meta.family.clone()
    };
    if glyph_coverage(&font, &header) >= 0.5 {
        let mut size = 44.0f32;
        while size > 20.0 && text_width(&font, &header, size) > max_x - margin {
            size -= 2.0;
        }
        let scaled = font.as_scaled(ab_glyph::PxScale::from(size));
        let baseline = top + scaled.ascent();
        draw_font_text(&mut canvas, &font, &header, margin, baseline, size, INK);
        top = baseline - scaled.descent() + 18.0;
    } else {
        draw_bitmap_text(
            &mut canvas,
            &header.to_uppercase(),
            margin as i32,
            top as i32,
            3,
            INK,
        );
        top += 7.0 * 3.0 + 18.0;
    }
    fill_rect(
        &mut canvas,
        margin as u32,
        top as u32,
        FONT_CARD_WIDTH - (margin as u32) * 2,
        3,
        ACCENT,
    );
    top += 24.0;
    let variable = if meta.variable { " · Variable" } else { "" };
    let meta_line = format!(
        "{} · {} glyphs · {} UPM{variable}",
        meta.style, meta.glyphs, meta.units_per_em
    );
    if glyph_coverage(&font, &meta_line) >= 0.75 {
        let size = 18.0f32;
        let scaled = font.as_scaled(ab_glyph::PxScale::from(size));
        let baseline = top + scaled.ascent();
        draw_font_text(
            &mut canvas,
            &font,
            &meta_line,
            margin,
            baseline,
            size,
            MUTED,
        );
        top = baseline - scaled.descent() + 34.0;
    } else {
        draw_bitmap_text(&mut canvas, &meta_line, margin as i32, top as i32, 2, MUTED);
        top += 7.0 * 2.0 + 34.0;
    }
    let mut lines = vec![
        ("Aa Bb Cc Dd Ee Ff Gg 0123456789", 56.0f32),
        ("The quick brown fox jumps over the lazy dog.", 36.0),
        ("!@#$%^&*()_+-=[]{}|;:'\",.<>?/", 24.0),
        ("The quick brown fox jumps over the lazy dog.", 16.0),
    ];
    if font_has_cjk(&font) {
        lines.push(("永和九年，岁在癸丑 · 敏捷的棕色狐狸", 28.0));
    }
    for (text, size) in lines {
        let scaled = font.as_scaled(ab_glyph::PxScale::from(size));
        let baseline = top + scaled.ascent();
        if baseline > FONT_CARD_HEIGHT as f32 - 28.0 {
            break;
        }
        draw_font_text(&mut canvas, &font, text, margin, baseline, size, INK);
        top = baseline - scaled.descent() + 18.0;
    }
    encode_png(&image::DynamicImage::ImageRgba8(canvas))
}

const INK: [u8; 4] = [0x0F, 0x17, 0x2A, 0xFF];
const MUTED: [u8; 4] = [0x47, 0x55, 0x69, 0xFF];
const ACCENT: [u8; 4] = [0x00, 0x6C, 0xEC, 0xFF];

fn font_has_cjk(font: &ab_glyph::FontRef<'_>) -> bool {
    font.glyph_id('永').0 != 0 && (font.glyph_id('汉').0 != 0 || font.glyph_id('中').0 != 0)
}

fn glyph_coverage(font: &ab_glyph::FontRef<'_>, text: &str) -> f32 {
    let mut total = 0.0f32;
    let mut hit = 0.0f32;
    for ch in text.chars() {
        if ch.is_whitespace() {
            continue;
        }
        total += 1.0;
        if font.glyph_id(ch).0 != 0 {
            hit += 1.0;
        }
    }
    if total == 0.0 { 1.0 } else { hit / total }
}

fn text_width(font: &ab_glyph::FontRef<'_>, text: &str, size: f32) -> f32 {
    let scaled = font.as_scaled(ab_glyph::PxScale::from(size));
    let mut width = 0.0f32;
    let mut previous = ab_glyph::GlyphId(0);
    for ch in text.chars() {
        let id = scaled.glyph_id(ch);
        width += scaled.kern(previous, id);
        width += scaled.h_advance(id);
        previous = id;
    }
    width
}

fn draw_font_text(
    canvas: &mut image::RgbaImage,
    font: &ab_glyph::FontRef<'_>,
    text: &str,
    origin_x: f32,
    baseline: f32,
    size: f32,
    color: [u8; 4],
) {
    let max_x = FONT_CARD_WIDTH as f32 - origin_x;
    let scale = ab_glyph::PxScale::from(size);
    let scaled = font.as_scaled(scale);
    let mut cursor = origin_x;
    let mut previous = ab_glyph::GlyphId(0);
    for ch in text.chars() {
        let id = scaled.glyph_id(ch);
        cursor += scaled.kern(previous, id);
        if cursor > max_x {
            break;
        }
        let glyph = id.with_scale_and_position(scale, ab_glyph::point(cursor, baseline));
        if let Some(outlined) = scaled.outline_glyph(glyph) {
            let bounds = outlined.px_bounds();
            outlined.draw(|x, y, coverage| {
                blend_pixel(
                    canvas,
                    x as i32 + bounds.min.x as i32,
                    y as i32 + bounds.min.y as i32,
                    color,
                    coverage,
                );
            });
        }
        cursor += scaled.h_advance(id);
        previous = id;
    }
}

fn blend_pixel(image: &mut image::RgbaImage, x: i32, y: i32, color: [u8; 4], coverage: f32) {
    if x < 0 || y < 0 {
        return;
    }
    let (x, y) = (x as u32, y as u32);
    if x >= image.width() || y >= image.height() {
        return;
    }
    let coverage = coverage.clamp(0.0, 1.0);
    if coverage <= 0.0 {
        return;
    }
    let pixel = image.get_pixel_mut(x, y);
    for channel in 0..3 {
        let source = f32::from(color[channel]);
        let destination = f32::from(pixel[channel]);
        pixel[channel] = (source * coverage + destination * (1.0 - coverage)).round() as u8;
    }
    pixel[3] = 255;
}

fn fill_rect(
    image: &mut image::RgbaImage,
    x: u32,
    y: u32,
    width: u32,
    height: u32,
    color: [u8; 4],
) {
    for py in y..y.saturating_add(height) {
        for px in x..x.saturating_add(width) {
            if px < image.width() && py < image.height() {
                image.put_pixel(px, py, image::Rgba(color));
            }
        }
    }
}

fn draw_bitmap_text(
    image: &mut image::RgbaImage,
    text: &str,
    mut x: i32,
    y: i32,
    scale: i32,
    color: [u8; 4],
) {
    if scale <= 0 {
        return;
    }
    for ch in text.chars() {
        let rows = bitmap_glyph(ch);
        for (row, bits) in rows.iter().enumerate() {
            for col in 0..5 {
                if bits & (1 << (4 - col)) == 0 {
                    continue;
                }
                fill_rect(
                    image,
                    (x + col * scale).max(0) as u32,
                    (y + row as i32 * scale).max(0) as u32,
                    scale as u32,
                    scale as u32,
                    color,
                );
            }
        }
        x += 6 * scale;
    }
}

fn bitmap_glyph(ch: char) -> [u8; 7] {
    match ch.to_ascii_uppercase() {
        'A' => [
            0b01110, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001,
        ],
        'B' => [
            0b11110, 0b10001, 0b10001, 0b11110, 0b10001, 0b10001, 0b11110,
        ],
        'C' => [
            0b01111, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b01111,
        ],
        'D' => [
            0b11110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b11110,
        ],
        'E' => [
            0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b11111,
        ],
        'F' => [
            0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b10000,
        ],
        'G' => [
            0b01111, 0b10000, 0b10000, 0b10111, 0b10001, 0b10001, 0b01111,
        ],
        'H' => [
            0b10001, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001,
        ],
        'I' => [
            0b01110, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110,
        ],
        'J' => [
            0b00111, 0b00010, 0b00010, 0b00010, 0b00010, 0b10010, 0b01100,
        ],
        'K' => [
            0b10001, 0b10010, 0b10100, 0b11000, 0b10100, 0b10010, 0b10001,
        ],
        'L' => [
            0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b11111,
        ],
        'M' => [
            0b10001, 0b11011, 0b10101, 0b10101, 0b10001, 0b10001, 0b10001,
        ],
        'N' => [
            0b10001, 0b11001, 0b10101, 0b10011, 0b10001, 0b10001, 0b10001,
        ],
        'O' => [
            0b01110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110,
        ],
        'P' => [
            0b11110, 0b10001, 0b10001, 0b11110, 0b10000, 0b10000, 0b10000,
        ],
        'Q' => [
            0b01110, 0b10001, 0b10001, 0b10001, 0b10101, 0b10010, 0b01101,
        ],
        'R' => [
            0b11110, 0b10001, 0b10001, 0b11110, 0b10100, 0b10010, 0b10001,
        ],
        'S' => [
            0b01111, 0b10000, 0b10000, 0b01110, 0b00001, 0b00001, 0b11110,
        ],
        'T' => [
            0b11111, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100,
        ],
        'U' => [
            0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110,
        ],
        'V' => [
            0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01010, 0b00100,
        ],
        'W' => [
            0b10001, 0b10001, 0b10001, 0b10101, 0b10101, 0b10101, 0b01010,
        ],
        'X' => [
            0b10001, 0b10001, 0b01010, 0b00100, 0b01010, 0b10001, 0b10001,
        ],
        'Y' => [
            0b10001, 0b10001, 0b01010, 0b00100, 0b00100, 0b00100, 0b00100,
        ],
        'Z' => [
            0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b10000, 0b11111,
        ],
        '0' => [
            0b01110, 0b10001, 0b10011, 0b10101, 0b11001, 0b10001, 0b01110,
        ],
        '1' => [
            0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110,
        ],
        '2' => [
            0b01110, 0b10001, 0b00001, 0b00010, 0b00100, 0b01000, 0b11111,
        ],
        '3' => [
            0b11110, 0b00001, 0b00001, 0b01110, 0b00001, 0b00001, 0b11110,
        ],
        '4' => [
            0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010,
        ],
        '5' => [
            0b11111, 0b10000, 0b10000, 0b11110, 0b00001, 0b00001, 0b11110,
        ],
        '6' => [
            0b01110, 0b10000, 0b10000, 0b11110, 0b10001, 0b10001, 0b01110,
        ],
        '7' => [
            0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000,
        ],
        '8' => [
            0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110,
        ],
        '9' => [
            0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00001, 0b01110,
        ],
        '-' => [0, 0, 0, 0b01110, 0, 0, 0],
        '.' | '·' => [0, 0, 0, 0, 0, 0b01100, 0b01100],
        ':' => [0, 0b01100, 0b01100, 0, 0b01100, 0b01100, 0],
        '/' => [
            0b00001, 0b00010, 0b00010, 0b00100, 0b01000, 0b01000, 0b10000,
        ],
        ' ' => [0, 0, 0, 0, 0, 0, 0],
        _ => [
            0b11111, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b11111,
        ],
    }
}

fn preview_office(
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

fn office_noun(ext: &str) -> String {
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

fn office_blocked(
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
enum OfficeFault {
    Unsafe,
    Invalid,
}

fn extract_office_markdown(path: &Path, ext: &str) -> Result<(String, bool), OfficeFault> {
    let file_len = std::fs::metadata(path)
        .map_err(|_| OfficeFault::Invalid)?
        .len();
    if file_len > MAX_OFFICE_ARCHIVE_BYTES {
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

struct ZipRecord {
    name: String,
    method: u16,
    flags: u16,
    compressed: u64,
    uncompressed: u64,
    local_offset: u64,
}

fn scan_zip_records(central: &[u8], max_entries: usize) -> Result<Vec<ZipRecord>, OfficeFault> {
    let mut records = Vec::new();
    let mut cursor = 0usize;
    while cursor + 46 <= central.len() && records.len() < max_entries {
        if central[cursor..cursor + 4] != [0x50, 0x4b, 0x01, 0x02] {
            break;
        }
        let flags = u16_at(central, cursor + 8);
        let method = u16_at(central, cursor + 10);
        let compressed = u32_at(central, cursor + 20);
        let uncompressed = u32_at(central, cursor + 24);
        let name_len = usize::from(u16_at(central, cursor + 28));
        let extra_len = usize::from(u16_at(central, cursor + 30));
        let comment_len = usize::from(u16_at(central, cursor + 32));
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
        let name_bytes = &central[cursor + 46..cursor + 46 + name_len];
        let extra = &central[cursor + 46 + name_len..cursor + 46 + name_len + extra_len];
        let (uncompressed, compressed, local_offset) =
            zip64_sizes(extra, uncompressed, compressed, local_offset)
                .map_err(|_| OfficeFault::Invalid)?;
        records.push(ZipRecord {
            name: decode_zip_name(name_bytes, flags),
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

fn declared_office_bomb(uncompressed: u64, compressed: u64) -> bool {
    if uncompressed <= MAX_OFFICE_XML_ENTRY_BYTES {
        return false;
    }
    compressed == 0 || uncompressed / compressed.max(1) > ZIP_BOMB_RATIO
}

fn read_named_record(
    path: &Path,
    records: &[ZipRecord],
    name: &str,
    budget: &mut u64,
) -> Result<Vec<u8>, OfficeFault> {
    let record = find_record(records, name).ok_or(OfficeFault::Invalid)?;
    read_zip_record(path, record, budget)
}

fn find_record<'a>(records: &'a [ZipRecord], name: &str) -> Option<&'a ZipRecord> {
    let want = zip_name_key(name);
    records
        .iter()
        .find(|record| zip_name_key(&record.name) == want)
}

fn zip_name_key(name: &str) -> String {
    name.replace('\\', "/")
        .trim_start_matches("./")
        .trim_start_matches('/')
        .to_string()
}

fn read_zip_record(
    path: &Path,
    record: &ZipRecord,
    budget: &mut u64,
) -> Result<Vec<u8>, OfficeFault> {
    if record.flags & 1 != 0 || (record.method != 0 && record.method != 8) {
        return Err(OfficeFault::Invalid);
    }
    if declared_office_bomb(record.uncompressed, record.compressed) {
        return Err(OfficeFault::Unsafe);
    }
    let mut file = File::open(path).map_err(|_| OfficeFault::Invalid)?;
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

fn read_capped_bytes<R: Read>(reader: R, cap: u64) -> Result<Vec<u8>, OfficeFault> {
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

fn xml_lossy(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

fn docx_markdown(
    path: &Path,
    records: &[ZipRecord],
    budget: &mut u64,
) -> Result<String, OfficeFault> {
    let bytes = read_named_record(path, records, "word/document.xml", budget)?;
    let xml = xml_lossy(&bytes);
    let mut blocks = Vec::new();
    for (_local, inner) in element_inners(&xml, &["p"]) {
        let text = element_text(inner);
        if !text.is_empty() {
            blocks.push(text);
        }
    }
    if blocks.is_empty() {
        let text = element_text(&xml);
        if text.is_empty() {
            return Err(OfficeFault::Invalid);
        }
        return Ok(text);
    }
    Ok(blocks.join("\n\n"))
}

fn odt_markdown(
    path: &Path,
    records: &[ZipRecord],
    budget: &mut u64,
) -> Result<String, OfficeFault> {
    let bytes = read_named_record(path, records, "content.xml", budget)?;
    let xml = xml_lossy(&bytes);
    let mut blocks = Vec::new();
    for (local, inner) in element_inners(&xml, &["p", "h"]) {
        let text = element_text(inner);
        if text.is_empty() {
            continue;
        }
        if local == "h" {
            blocks.push(format!("## {text}"));
        } else {
            blocks.push(text);
        }
    }
    if blocks.is_empty() {
        Err(OfficeFault::Invalid)
    } else {
        Ok(blocks.join("\n\n"))
    }
}

fn pptx_markdown(
    path: &Path,
    records: &[ZipRecord],
    budget: &mut u64,
) -> Result<String, OfficeFault> {
    let mut slides = Vec::new();
    for record in records {
        if let Some(number) = slide_number(&record.name) {
            slides.push((number, record));
        }
    }
    slides.sort_by_key(|item| item.0);
    slides.dedup_by_key(|item| item.0);
    if slides.is_empty() {
        return Err(OfficeFault::Invalid);
    }
    let mut out = String::new();
    for (number, record) in slides {
        let bytes = read_zip_record(path, record, budget)?;
        let xml = xml_lossy(&bytes);
        let mut lines = Vec::new();
        for (_local, inner) in element_inners(&xml, &["p"]) {
            let text = element_text(inner);
            if !text.is_empty() {
                lines.push(text);
            }
        }
        if lines.is_empty() {
            let text = element_text(&xml);
            if !text.is_empty() {
                lines.push(text);
            }
        }
        if !out.is_empty() {
            out.push_str("\n\n");
        }
        out.push_str(&format!("## Slide {number}"));
        if !lines.is_empty() {
            out.push_str("\n\n");
            out.push_str(&lines.join("\n"));
        }
        if out.len() >= MAX_OFFICE_MARKDOWN {
            break;
        }
    }
    Ok(out)
}

fn slide_number(name: &str) -> Option<u32> {
    let name = zip_name_key(name);
    let file = name
        .strip_prefix("ppt/slides/slide")?
        .strip_suffix(".xml")?;
    if file.contains('/') {
        return None;
    }
    let number = file.parse().ok()?;
    (1..=10).contains(&number).then_some(number)
}

fn xlsx_markdown(
    path: &Path,
    records: &[ZipRecord],
    budget: &mut u64,
) -> Result<String, OfficeFault> {
    let bytes = read_named_record(path, records, "xl/sharedStrings.xml", budget)?;
    let xml = xml_lossy(&bytes);
    let mut lines = Vec::new();
    for (_local, inner) in element_inners(&xml, &["si"]) {
        if lines.len() >= 80 {
            break;
        }
        let text = element_text(inner);
        if !text.is_empty() {
            lines.push(format!("- {text}"));
        }
    }
    if lines.is_empty() {
        Err(OfficeFault::Invalid)
    } else {
        Ok(lines.join("\n"))
    }
}

fn epub_markdown(
    path: &Path,
    records: &[ZipRecord],
    budget: &mut u64,
) -> Result<String, OfficeFault> {
    let mut chosen = Vec::new();
    for record in records {
        let name = zip_name_key(&record.name).to_ascii_lowercase();
        if name.starts_with("meta-inf/") {
            continue;
        }
        if name.ends_with(".xhtml") || name.ends_with(".html") || name.ends_with(".htm") {
            chosen.push(record);
        }
        if chosen.len() == 4 {
            break;
        }
    }
    if chosen.is_empty() {
        return Err(OfficeFault::Invalid);
    }
    let mut blocks = Vec::new();
    for record in chosen {
        let bytes = read_zip_record(path, record, budget)?;
        let xml = xml_lossy(&bytes);
        let mut paragraphs = Vec::new();
        for (local, inner) in element_inners(&xml, &["h1", "h2", "h3", "h4", "h5", "h6", "h", "p"])
        {
            let text = collapse_whitespace(&element_text(inner));
            if text.is_empty() {
                continue;
            }
            if local.starts_with('h') {
                paragraphs.push(format!("## {text}"));
            } else {
                paragraphs.push(text);
            }
        }
        if paragraphs.is_empty() {
            let text = collapse_whitespace(&element_text(&xml));
            if !text.is_empty() {
                paragraphs.push(text);
            }
        }
        if !paragraphs.is_empty() {
            blocks.push(paragraphs.join("\n\n"));
        }
        if blocks.join("\n\n").len() >= MAX_OFFICE_MARKDOWN {
            break;
        }
    }
    if blocks.is_empty() {
        Err(OfficeFault::Invalid)
    } else {
        Ok(blocks.join("\n\n"))
    }
}

fn element_inners<'a>(xml: &'a str, locals: &[&str]) -> Vec<(&'a str, &'a str)> {
    let bytes = xml.as_bytes();
    let mut found = Vec::new();
    let mut index = 0usize;
    while index < bytes.len() {
        if bytes[index] == b'<'
            && let Some((local, _)) = tag_local_name(xml, index)
            && locals.contains(&local)
            && let Some(relative) = xml[index..].find('>')
        {
            let tag_end = index + relative;
            let self_closing = tag_end > index && bytes[tag_end - 1] == b'/';
            if self_closing {
                found.push((local, ""));
                index = tag_end + 1;
                continue;
            }
            if let Some(close_at) = find_matching_close(xml, tag_end + 1, local) {
                found.push((local, &xml[tag_end + 1..close_at]));
                index = skip_close_tag(xml, close_at);
                continue;
            }
        }
        index += 1;
    }
    found
}

fn tag_local_name(xml: &str, index: usize) -> Option<(&str, usize)> {
    let bytes = xml.as_bytes();
    if bytes.get(index) != Some(&b'<') {
        return None;
    }
    let mut cursor = index + 1;
    if matches!(bytes.get(cursor), Some(b'/' | b'!' | b'?')) {
        return None;
    }
    let start = cursor;
    while cursor < bytes.len() {
        let byte = bytes[cursor];
        if byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b':' | b'-' | b'.') {
            cursor += 1;
            continue;
        }
        break;
    }
    if cursor == start {
        return None;
    }
    let name = &xml[start..cursor];
    let local = name.rsplit(':').next().unwrap_or(name);
    let next = bytes.get(cursor).copied().unwrap_or(b'>');
    if !(next.is_ascii_whitespace() || next == b'>' || next == b'/') {
        return None;
    }
    Some((local, cursor))
}

fn is_close_tag(xml: &str, index: usize, local: &str) -> bool {
    let bytes = xml.as_bytes();
    if bytes.get(index) != Some(&b'<') || bytes.get(index + 1) != Some(&b'/') {
        return false;
    }
    let start = index + 2;
    let mut cursor = start;
    while cursor < bytes.len() {
        let byte = bytes[cursor];
        if byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b':' | b'-' | b'.') {
            cursor += 1;
            continue;
        }
        break;
    }
    let name = &xml[start..cursor];
    let got = name.rsplit(':').next().unwrap_or(name);
    got == local && matches!(bytes.get(cursor), Some(b'>' | b' ' | b'\t' | b'\n' | b'\r'))
}

fn find_matching_close(xml: &str, from: usize, local: &str) -> Option<usize> {
    let bytes = xml.as_bytes();
    let mut depth = 1i32;
    let mut index = from;
    while index < bytes.len() {
        if bytes[index] == b'<' {
            if let Some((name, _)) = tag_local_name(xml, index) {
                if name == local
                    && let Some(relative) = xml[index..].find('>')
                {
                    let tag_end = index + relative;
                    let self_closing = tag_end > index && bytes[tag_end - 1] == b'/';
                    if !self_closing {
                        depth += 1;
                    }
                    index = tag_end + 1;
                    continue;
                }
            } else if is_close_tag(xml, index, local) {
                depth -= 1;
                if depth == 0 {
                    return Some(index);
                }
            }
        }
        index += 1;
    }
    None
}

fn skip_close_tag(xml: &str, index: usize) -> usize {
    xml[index..]
        .find('>')
        .map(|relative| index + relative + 1)
        .unwrap_or(xml.len())
}

fn element_text(inner: &str) -> String {
    let mut raw = String::new();
    let bytes = inner.as_bytes();
    let mut index = 0usize;
    while index < bytes.len() {
        if bytes[index] == b'<' {
            if inner[index..].starts_with("<!--") {
                index = inner[index..]
                    .find("-->")
                    .map(|relative| index + relative + 3)
                    .unwrap_or(inner.len());
                continue;
            }
            if inner[index..].starts_with("<![CDATA[") {
                let start = index + "<![CDATA[".len();
                if let Some(relative) = inner[start..].find("]]>") {
                    raw.push_str(&inner[start..start + relative]);
                    index = start + relative + 3;
                } else {
                    break;
                }
                continue;
            }
            index = inner[index..]
                .find('>')
                .map(|relative| index + relative + 1)
                .unwrap_or(inner.len());
            continue;
        }
        let next = inner[index..]
            .find('<')
            .map(|relative| index + relative)
            .unwrap_or(inner.len());
        raw.push_str(&inner[index..next]);
        index = next;
    }
    decode_xml_entities(&raw)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .trim()
        .to_string()
}

fn decode_xml_entities(text: &str) -> String {
    if !text.contains('&') {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find('&') {
        out.push_str(&rest[..start]);
        rest = &rest[start + 1..];
        let Some(end) = rest.find(';') else {
            out.push('&');
            break;
        };
        if end > 16 {
            out.push('&');
            continue;
        }
        let entity = &rest[..end];
        rest = &rest[end + 1..];
        match entity {
            "amp" => out.push('&'),
            "lt" => out.push('<'),
            "gt" => out.push('>'),
            "quot" => out.push('"'),
            "apos" => out.push('\''),
            _ => {
                let code = entity.strip_prefix('#').and_then(|body| {
                    if let Some(hex) = body.strip_prefix(['x', 'X']) {
                        u32::from_str_radix(hex, 16).ok()
                    } else {
                        body.parse().ok()
                    }
                });
                if let Some(ch) = code.and_then(char::from_u32) {
                    out.push(ch);
                } else {
                    out.push('&');
                    out.push_str(entity);
                    out.push(';');
                }
            }
        }
    }
    out.push_str(rest);
    out
}

fn collapse_whitespace(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn bound_text(text: &str, max: usize) -> (String, bool) {
    if text.len() <= max {
        return (text.to_string(), false);
    }
    let mut end = max;
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    (text[..end].to_string(), true)
}

fn pdf_oversize_preview(display_path: String, name: String, total_bytes: u64) -> FilePreview {
    FilePreview {
        path: display_path,
        name,
        kind: "pdf".to_string(),
        language: "pdf".to_string(),
        summary: format!(
            "PDF document · {} · too large for inline preview",
            format_byte_size(total_bytes)
        ),
        ..FilePreview::default()
    }
}

#[cfg(not(target_os = "macos"))]
fn preview_pdf_portable(
    path: &Path,
    display_path: String,
    name: String,
    total_bytes: u64,
    page: u32,
) -> FilePreview {
    let count = pdf_page_count(path).unwrap_or(0);
    let shown = if page == 0 {
        1
    } else if count == 0 {
        page
    } else {
        page.clamp(1, count)
    };
    if let Some(png) = rasterize_pdf(path, shown)
        && let Some(image) = cached_render(path, shown, || Some(png))
    {
        let (width, height) = png_file_dimensions(&image).unwrap_or((0, 0));
        return pdf_preview(
            display_path,
            name,
            total_bytes,
            shown,
            count,
            image.to_string_lossy().into_owned(),
            width,
            height,
        );
    }
    if let Some(text) = pdftotext_page(path, shown) {
        let (markdown, truncated) = bound_text(&text, MAX_OFFICE_MARKDOWN);
        let mut preview = pdf_preview(
            display_path,
            name,
            total_bytes,
            shown,
            count,
            String::new(),
            0,
            0,
        );
        preview.markdown = markdown;
        preview.truncated = truncated;
        return preview;
    }
    pdf_preview(
        display_path,
        name,
        total_bytes,
        shown,
        count,
        String::new(),
        0,
        0,
    )
}

#[cfg(not(target_os = "macos"))]
fn pdf_page_count(path: &Path) -> Option<u32> {
    pdfinfo_page_count(path).or_else(|| scan_pdf_pages(path))
}

#[cfg(not(target_os = "macos"))]
fn pdfinfo_page_count(path: &Path) -> Option<u32> {
    let path = path.to_string_lossy();
    let output = run_command("pdfinfo", &[path.as_ref()], PROBE_TIMEOUT)?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("Pages:") {
            return rest.trim().parse().ok();
        }
    }
    None
}

#[cfg(not(target_os = "macos"))]
fn scan_pdf_pages(path: &Path) -> Option<u32> {
    let mut file = File::open(path).ok()?;
    let mut carry = [0u8; 32];
    let mut carry_len = 0usize;
    let mut buffer = [0u8; 64 * 1024];
    let mut total = 0u32;
    loop {
        let read = file.read(&mut buffer).ok()?;
        if read == 0 {
            total = total.saturating_add(count_pdf_page_objects(&carry[..carry_len]));
            break;
        }
        let mut window = Vec::with_capacity(carry_len + read);
        window.extend_from_slice(&carry[..carry_len]);
        window.extend_from_slice(&buffer[..read]);
        let last = read < buffer.len();
        let limit = if last {
            window.len()
        } else {
            window.len().saturating_sub(carry.len())
        };
        total = total.saturating_add(count_pdf_page_objects(&window[..limit]));
        if last {
            break;
        }
        carry_len = window.len() - limit;
        carry[..carry_len].copy_from_slice(&window[limit..]);
    }
    Some(total).filter(|count| *count > 0)
}

#[cfg(not(target_os = "macos"))]
fn count_pdf_page_objects(data: &[u8]) -> u32 {
    let mut count = 0u32;
    let mut index = 0usize;
    while index + 9 < data.len() {
        if data[index..].starts_with(b"/Type") {
            let mut cursor = index + 5;
            while data.get(cursor).is_some_and(u8::is_ascii_whitespace) {
                cursor += 1;
            }
            if data.get(cursor) == Some(&b'/') && data[cursor + 1..].starts_with(b"Page") {
                let after = cursor + 5;
                if data.get(after) != Some(&b's') {
                    count = count.saturating_add(1);
                }
                index = after;
                continue;
            }
        }
        index += 1;
    }
    count
}

#[cfg(not(target_os = "macos"))]
fn rasterize_pdf(path: &Path, page: u32) -> Option<Vec<u8>> {
    pdftoppm_page(path, page).or_else(|| mutool_page(path, page))
}

#[cfg(not(target_os = "macos"))]
fn pdftoppm_page(path: &Path, page: u32) -> Option<Vec<u8>> {
    let dest = temp_preview_path("png");
    let prefix = dest.with_extension("");
    let page = page.to_string();
    let prefix_text = prefix.to_string_lossy();
    let path_text = path.to_string_lossy();
    let output = run_command(
        "pdftoppm",
        &[
            "-png",
            "-r",
            "144",
            "-f",
            page.as_str(),
            "-l",
            page.as_str(),
            "-singlefile",
            path_text.as_ref(),
            prefix_text.as_ref(),
        ],
        RENDER_TIMEOUT,
    )?;
    let png_path = prefix.with_extension("png");
    let bytes = read_png_file(&png_path);
    let _ = std::fs::remove_file(&png_path);
    if output.status.success() { bytes } else { None }
}

#[cfg(not(target_os = "macos"))]
fn mutool_page(path: &Path, page: u32) -> Option<Vec<u8>> {
    let dest = temp_preview_path("png");
    let dest_text = dest.to_string_lossy();
    let path_text = path.to_string_lossy();
    let page = page.to_string();
    let output = run_command(
        "mutool",
        &[
            "draw",
            "-F",
            "png",
            "-r",
            "144",
            "-o",
            dest_text.as_ref(),
            path_text.as_ref(),
            page.as_str(),
        ],
        RENDER_TIMEOUT,
    )?;
    let bytes = read_png_file(&dest);
    let _ = std::fs::remove_file(&dest);
    if output.status.success() { bytes } else { None }
}

#[cfg(not(target_os = "macos"))]
fn pdftotext_page(path: &Path, page: u32) -> Option<String> {
    let page = page.to_string();
    let path_text = path.to_string_lossy();
    let output = run_command(
        "pdftotext",
        &[
            "-f",
            page.as_str(),
            "-l",
            page.as_str(),
            path_text.as_ref(),
            "-",
        ],
        RENDER_TIMEOUT,
    )?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
    (!text.is_empty()).then_some(text)
}

#[cfg(not(target_os = "macos"))]
fn read_png_file(path: &Path) -> Option<Vec<u8>> {
    let bytes = std::fs::read(path).ok()?;
    bytes.starts_with(b"\x89PNG\r\n\x1a\n").then_some(bytes)
}

#[cfg(not(target_os = "macos"))]
fn temp_preview_path(ext: &str) -> PathBuf {
    use std::sync::atomic::{AtomicU64, Ordering};
    static SEQ: AtomicU64 = AtomicU64::new(1);
    let seq = SEQ.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!("spark-preview-{}-{seq}.{ext}", std::process::id()))
}

fn cached_media_image(path: &Path, video: bool) -> Option<PathBuf> {
    #[cfg(target_os = "macos")]
    {
        let _ = video;
        cached_render(path, 0, || platform_quicklook(path))
    }
    #[cfg(not(target_os = "macos"))]
    {
        if !video {
            return None;
        }
        cached_render(path, 0, || ffmpeg_poster(path))
    }
}

#[cfg(not(target_os = "macos"))]
fn ffprobe_media(path: &Path) -> Option<(u64, u32, u32)> {
    let path_text = path.to_string_lossy();
    let output = run_command(
        "ffprobe",
        &[
            "-v",
            "error",
            "-show_entries",
            "format=duration:stream=width,height",
            "-of",
            "default=noprint_wrappers=1",
            path_text.as_ref(),
        ],
        PROBE_TIMEOUT,
    )?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let parsed = parse_ffprobe(&text);
    (parsed.0 > 0 || parsed.1 > 0 || parsed.2 > 0).then_some(parsed)
}

#[cfg(not(target_os = "macos"))]
fn parse_ffprobe(text: &str) -> (u64, u32, u32) {
    let mut duration_ms = 0u64;
    let mut width = 0u32;
    let mut height = 0u32;
    let mut pending_width = 0u32;
    for line in text.lines() {
        let line = line.trim();
        if let Some(value) = line.strip_prefix("width=") {
            pending_width = value.parse().unwrap_or(0);
        } else if let Some(value) = line.strip_prefix("height=") {
            let pending_height = value.parse().unwrap_or(0);
            if width == 0 && height == 0 && pending_width > 0 && pending_height > 0 {
                width = pending_width;
                height = pending_height;
            }
            pending_width = 0;
        } else if let Some(value) = line.strip_prefix("duration=")
            && let Ok(seconds) = value.parse::<f64>()
            && seconds.is_finite()
            && seconds > 0.0
        {
            duration_ms = (seconds * 1000.0).round() as u64;
        }
    }
    (duration_ms, width, height)
}

#[cfg(not(target_os = "macos"))]
fn ffmpeg_poster(path: &Path) -> Option<Vec<u8>> {
    ffmpeg_frame(path, "1").or_else(|| ffmpeg_frame(path, "0"))
}

#[cfg(not(target_os = "macos"))]
fn ffmpeg_frame(path: &Path, seek: &str) -> Option<Vec<u8>> {
    let dest = temp_preview_path("png");
    let dest_text = dest.to_string_lossy();
    let path_text = path.to_string_lossy();
    let output = run_command(
        "ffmpeg",
        &[
            "-y",
            "-ss",
            seek,
            "-i",
            path_text.as_ref(),
            "-frames:v",
            "1",
            "-vf",
            "scale=1024:-2",
            dest_text.as_ref(),
        ],
        RENDER_TIMEOUT,
    )?;
    let bytes = read_png_file(&dest);
    let _ = std::fs::remove_file(&dest);
    if output.status.success() { bytes } else { None }
}

#[cfg(not(target_os = "macos"))]
fn run_command(program: &str, args: &[&str], timeout: Duration) -> Option<std::process::Output> {
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .ok()?;
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    finish_command(&mut child, stdout, stderr, timeout)
}

#[cfg(not(target_os = "macos"))]
fn finish_command(
    child: &mut std::process::Child,
    stdout: Option<std::process::ChildStdout>,
    stderr: Option<std::process::ChildStderr>,
    timeout: Duration,
) -> Option<std::process::Output> {
    let stdout_handle = std::thread::spawn(move || read_capped_pipe(stdout, 8 * 1024 * 1024));
    let stderr_handle = std::thread::spawn(move || read_capped_pipe(stderr, 1024 * 1024));
    let started = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) if started.elapsed() >= timeout => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(20)),
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
        }
    };
    let stdout = stdout_handle.join().unwrap_or_default();
    let stderr = stderr_handle.join().unwrap_or_default();
    status.map(|status| std::process::Output {
        status,
        stdout,
        stderr,
    })
}

#[cfg(not(target_os = "macos"))]
fn read_capped_pipe<R: Read>(pipe: Option<R>, cap: u64) -> Vec<u8> {
    let mut buffer = Vec::new();
    if let Some(pipe) = pipe {
        let _ = pipe.take(cap).read_to_end(&mut buffer);
    }
    buffer
}

fn wav_file_duration(path: &Path) -> Option<u64> {
    let bytes = read_prefix(path, 64 * 1024)?;
    wav_duration_ms(&bytes)
}

fn wav_duration_ms(data: &[u8]) -> Option<u64> {
    if data.len() < 12 || &data[..4] != b"RIFF" || &data[8..12] != b"WAVE" {
        return None;
    }
    let mut offset = 12usize;
    let mut sample_rate = 0u32;
    let mut channels = 0u16;
    let mut bits = 0u16;
    let mut data_len = None;
    while offset + 8 <= data.len() {
        let id = &data[offset..offset + 4];
        let size = u32::from_le_bytes(data[offset + 4..offset + 8].try_into().ok()?) as usize;
        let body = offset + 8;
        if id == b"fmt " && size >= 16 && body + 16 <= data.len() {
            channels = u16::from_le_bytes([data[body + 2], data[body + 3]]);
            sample_rate = u32::from_le_bytes(data[body + 4..body + 8].try_into().ok()?);
            bits = u16::from_le_bytes([data[body + 14], data[body + 15]]);
        } else if id == b"data" {
            data_len = Some(u64::from(size as u32));
            break;
        }
        let padded = size + (size & 1);
        offset = body.checked_add(padded)?;
    }
    let data_len = data_len?;
    if sample_rate == 0 || channels == 0 || bits < 8 {
        return None;
    }
    let bytes_per_second = u64::from(sample_rate) * u64::from(channels) * (u64::from(bits) / 8);
    if bytes_per_second == 0 {
        return None;
    }
    Some(data_len.saturating_mul(1000) / bytes_per_second)
}

fn zip_summary(listing: &ZipListing, total_bytes: u64) -> String {
    let count = if listing.entry_count_capped {
        "4,096+ items".to_string()
    } else {
        let total = listing.entries.len();
        let noun = if total == 1 { "item" } else { "items" };
        format!("{total} {noun}")
    };
    let mut summary = format!(
        "{count} · {} uncompressed · {} archive",
        format_byte_size(listing.uncompressed),
        format_byte_size(total_bytes)
    );
    if let Some(suffix) = zip_bomb_suffix(listing.uncompressed, listing.compressed) {
        summary.push_str(&suffix);
    }
    summary
}

fn zip_bomb_suffix(uncompressed: u64, compressed: u64) -> Option<String> {
    let ratio = uncompressed.checked_div(compressed).unwrap_or(u64::MAX);
    let suspicious = uncompressed > ZIP_BOMB_ABSOLUTE
        || (uncompressed > ZIP_BOMB_UNCOMPRESSED && ratio > ZIP_BOMB_RATIO);
    if !suspicious {
        return None;
    }
    let label = if compressed == 0 {
        "∞:1".to_string()
    } else {
        format!("{ratio}:1")
    };
    Some(format!(" · ⚠ Suspected ZIP bomb (ratio {label})"))
}

#[cfg(target_os = "macos")]
mod macos {
    use std::ffi::{CStr, c_char, c_void};
    use std::path::Path;
    use std::sync::atomic::{AtomicBool, Ordering};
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

    struct RunLoopSlot(Mutex<Option<*mut c_void>>);

    // The pointer is a `CFRunLoopRef` borrowed from the rendering thread. It is
    // cleared under this mutex before that thread leaves `quicklook_now`, and
    // `CFRunLoopWakeUp` only runs while the mutex is held.
    #[allow(clippy::non_send_fields_in_send_ty)]
    unsafe impl Send for RunLoopSlot {}
    #[allow(clippy::non_send_fields_in_send_ty)]
    unsafe impl Sync for RunLoopSlot {}

    impl RunLoopSlot {
        fn new() -> Self {
            Self(Mutex::new(None))
        }

        fn store(&self, run_loop: *mut c_void) {
            *self.lock() = Some(run_loop);
        }

        fn clear(&self) {
            *self.lock() = None;
        }

        fn wake_if_present(&self) {
            let guard = self.lock();
            if let Some(run_loop) = *guard {
                unsafe { CFRunLoopWakeUp(run_loop) }
            }
        }

        fn lock(&self) -> std::sync::MutexGuard<'_, Option<*mut c_void>> {
            self.0.lock().unwrap_or_else(|err| err.into_inner())
        }
    }

    struct ClearRunLoop<'a>(&'a RunLoopSlot);

    impl Drop for ClearRunLoop<'_> {
        fn drop(&mut self) {
            self.0.clear();
        }
    }

    struct RenderSlot {
        done: AtomicBool,
        success: AtomicBool,
        run_loop: RunLoopSlot,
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
            run_loop: RunLoopSlot::new(),
            png: Mutex::new(Vec::new()),
        });
        slot.run_loop.store(unsafe { CFRunLoopGetCurrent() });
        let _clear_run_loop = ClearRunLoop(&slot.run_loop);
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
            slot.run_loop.wake_if_present();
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
    use tokio_util::sync::CancellationToken;

    #[cfg(target_os = "macos")]
    use crate::files::preview_path_page;
    use crate::files::{format_byte_size, preview_path, preview_path_page_async};
    #[cfg(target_os = "macos")]
    use std::path::PathBuf;

    use super::header_dimensions;

    fn hold_preview_cache() -> (tempfile::TempDir, super::PreviewCacheDirGuard) {
        let root = tempfile::tempdir().expect("preview cache dir");
        let guard = super::PreviewCacheDirGuard::set(root.path().join("spark").join("previews"));
        (root, guard)
    }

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
        let (_preview_cache, _preview_cache_guard) = hold_preview_cache();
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
        let (_preview_cache, _preview_cache_guard) = hold_preview_cache();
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
        let (_preview_cache, _preview_cache_guard) = hold_preview_cache();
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

    #[test]
    fn zip_bomb_ratio_is_flagged_and_entry_cap_stays_bounded() {
        let root = tempfile::tempdir().unwrap();
        let bomb = root.path().join("bomb.zip");
        std::fs::write(
            &bomb,
            build_claimed_zip(&[Claimed {
                name: "notes.txt",
                data: b"x",
                method: 0,
                compressed_size: 1024,
                uncompressed_size: 80 * 1024 * 1024,
                zip64_uncompressed: None,
            }]),
        )
        .unwrap();
        let preview = preview_path(&bomb);
        assert_eq!(preview.kind, "archive", "{}", preview.summary);
        assert!(
            preview.summary.contains("Suspected ZIP bomb"),
            "{}",
            preview.summary
        );
        assert!(preview.summary.contains("ratio "), "{}", preview.summary);
        assert_eq!(preview.entries.len(), 1);

        let huge = root.path().join("huge.zip");
        std::fs::write(
            &huge,
            build_claimed_zip(&[Claimed {
                name: "big.bin",
                data: b"x",
                method: 0,
                compressed_size: 1024 * 1024,
                uncompressed_size: u32::MAX,
                zip64_uncompressed: Some(5 * 1024 * 1024 * 1024),
            }]),
        )
        .unwrap();
        let huge_preview = preview_path(&huge);
        assert!(
            huge_preview.summary.contains("Suspected ZIP bomb"),
            "{}",
            huge_preview.summary
        );

        let names: Vec<String> = (0..4_097).map(|index| format!("f{index:04}.txt")).collect();
        let many: Vec<Stored<'_>> = names
            .iter()
            .map(|name| Stored {
                name,
                data: b"",
                encrypted: false,
            })
            .collect();
        let capped_path = root.path().join("capped.zip");
        std::fs::write(&capped_path, build_zip(&many)).unwrap();
        let capped = preview_path(&capped_path);
        assert_eq!(capped.kind, "archive", "{}", capped.summary);
        assert!(
            capped.summary.contains("4,096+ items"),
            "{}",
            capped.summary
        );
        assert_eq!(capped.entries.len(), 60);
        assert!(capped.truncated);
    }

    #[test]
    fn image_pixel_bomb_is_rejected_without_a_full_decode() {
        let root = tempfile::tempdir().unwrap();
        let png = root.path().join("pixel-bomb.png");
        let mut ihdr = Vec::new();
        ihdr.extend_from_slice(&20_000u32.to_be_bytes());
        ihdr.extend_from_slice(&20_000u32.to_be_bytes());
        ihdr.extend_from_slice(&[8, 2, 0, 0, 0]);
        let mut bytes = b"\x89PNG\r\n\x1a\n".to_vec();
        push_chunk(&mut bytes, b"IHDR", &ihdr);
        std::fs::write(&png, &bytes).unwrap();
        assert!(std::fs::metadata(&png).unwrap().len() < 1024);
        let preview = preview_path(&png);
        assert_eq!(preview.kind, "binary", "{}", preview.summary);
        assert!(preview.image_path.is_empty(), "{}", preview.image_path);
        assert!(
            preview
                .summary
                .contains("Image too large for inline preview (20000×20000"),
            "{}",
            preview.summary
        );
    }

    #[test]
    fn docx_text_extracts_and_deflate_bomb_is_capped() {
        let root = tempfile::tempdir().unwrap();
        let xml = br#"<?xml version="1.0" encoding="UTF-8"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body>
    <w:p><w:r><w:t>Hello Spark</w:t></w:r></w:p>
    <w:p><w:r><w:t>Second &amp; line</w:t></w:r></w:p>
  </w:body>
</w:document>"#;
        let docx = root.path().join("note.docx");
        std::fs::write(
            &docx,
            build_zip(&[Stored {
                name: "word/document.xml",
                data: xml,
                encrypted: false,
            }]),
        )
        .unwrap();
        let (markdown, truncated) = super::extract_office_markdown(&docx, "docx").expect("docx");
        assert!(!truncated);
        assert!(markdown.contains("Hello Spark"), "{markdown}");
        assert!(markdown.contains("Second & line"), "{markdown}");

        let inflated = vec![0_u8; super::MAX_OFFICE_XML_ENTRY_BYTES as usize + 64 * 1024];
        let mut encoder =
            flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::fast());
        std::io::Write::write_all(&mut encoder, &inflated).unwrap();
        let compressed = encoder.finish().unwrap();
        assert!(compressed.len() < 128 * 1024, "{}", compressed.len());
        let cursor = std::io::Cursor::new(compressed.clone());
        let decoder = flate2::read::DeflateDecoder::new(cursor);
        assert!(
            super::read_capped_bytes(decoder, super::MAX_OFFICE_XML_ENTRY_BYTES).is_err(),
            "Read::take must stop the deflate expansion"
        );
        let bomb = root.path().join("bomb.docx");
        std::fs::write(
            &bomb,
            build_claimed_zip(&[Claimed {
                name: "word/document.xml",
                data: &compressed,
                method: 8,
                compressed_size: u32::try_from(compressed.len()).unwrap(),
                uncompressed_size: 64,
                zip64_uncompressed: None,
            }]),
        )
        .unwrap();
        assert!(super::extract_office_markdown(&bomb, "docx").is_err());

        let chapter = br#"<?xml version="1.0" encoding="UTF-8"?>
<html xmlns="http://www.w3.org/1999/xhtml"><body>
  <h1>Chapter One</h1>
  <p>Once upon a time.</p>
</body></html>"#;
        let epub = root.path().join("book.epub");
        std::fs::write(
            &epub,
            build_zip(&[
                Stored {
                    name: "META-INF/container.xml",
                    data: b"<container/>",
                    encrypted: false,
                },
                Stored {
                    name: "OEBPS/chapter1.xhtml",
                    data: chapter,
                    encrypted: false,
                },
            ]),
        )
        .unwrap();
        let (epub_md, epub_truncated) =
            super::extract_office_markdown(&epub, "epub").expect("epub");
        assert!(!epub_truncated);
        assert!(epub_md.contains("## Chapter One"), "{epub_md}");
        assert!(epub_md.contains("Once upon a time"), "{epub_md}");
    }

    #[test]
    fn svg_viewbox_and_wav_header_parse() {
        let view = br#"<?xml version="1.0"?>
<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 40"></svg>"#;
        assert_eq!(super::svg_dimensions(view), Some((64, 40)));
        let sized = br#"<svg width="100px" height="20px" viewBox="0 0 1 1">"#;
        assert_eq!(super::svg_dimensions(sized), Some((100, 20)));
        let mixed = br#"<svg width="100%" height="40" viewBox="0 0 80 20">"#;
        assert_eq!(super::svg_dimensions(mixed), Some((80, 20)));
        assert_eq!(super::wav_duration_ms(&wav_silence(8_000, 2)), Some(2_000));

        let root = tempfile::tempdir().unwrap();
        let (_preview_cache, _preview_cache_guard) = hold_preview_cache();
        let svg = root.path().join("mark.svg");
        std::fs::write(&svg, view).unwrap();
        let preview = preview_path(&svg);
        assert_eq!(preview.kind, "image", "{}", preview.summary);
        assert!(preview.summary.contains("SVG"), "{}", preview.summary);
        assert!(preview.summary.contains("64"), "{}", preview.summary);
        if preview.image_path == svg.to_string_lossy() {
            assert_eq!((preview.width, preview.height), (64, 40));
        } else {
            assert!(
                preview.image_path.contains("/spark/previews/"),
                "{}",
                preview.image_path
            );
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn font_specimen_renders_a_system_font() {
        let (_preview_cache, _preview_cache_guard) = hold_preview_cache();
        let candidates = [
            "/System/Library/Fonts/Supplemental/Arial.ttf",
            "/System/Library/Fonts/Helvetica.ttc",
            "/Library/Fonts/Arial.ttf",
        ];
        let Some(path) = candidates
            .iter()
            .map(std::path::PathBuf::from)
            .find(|path| path.is_file())
        else {
            return;
        };
        if let Ok(cache) = super::cache_path(&path, 0) {
            let _ = std::fs::remove_file(cache);
        }
        let bytes = std::fs::read(&path).unwrap();
        let face = ttf_parser::Face::parse(&bytes, 0).unwrap();
        let preview = preview_path(&path);
        assert_eq!(preview.kind, "image", "{}", preview.summary);
        assert!(
            preview.summary.starts_with("TrueType/OpenType Font · "),
            "{}",
            preview.summary
        );
        assert!(
            preview
                .summary
                .contains(&format!("{} glyphs", face.number_of_glyphs())),
            "{}",
            preview.summary
        );
        assert!(
            preview
                .summary
                .contains(&format_byte_size(bytes.len() as u64)),
            "{}",
            preview.summary
        );
        assert!(
            preview.markdown.contains("Units per em"),
            "{}",
            preview.markdown
        );
        assert!(
            preview
                .markdown
                .contains(&format!("**Glyphs:** {}", face.number_of_glyphs())),
            "{}",
            preview.markdown
        );
        assert_eq!((preview.width, preview.height), (1024, 720));
        assert!(
            preview.image_path.contains("/spark/previews/"),
            "{}",
            preview.image_path
        );
        let png = std::fs::read(&preview.image_path).expect("specimen png");
        assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
        let rendered = image::open(&preview.image_path).unwrap().into_rgba8();
        let ink = rendered
            .pixels()
            .filter(|pixel| pixel[0] < 240 || pixel[1] < 240 || pixel[2] < 240)
            .count();
        assert!(ink > 200, "specimen drew {ink} ink pixels");
        let again = preview_path(&path);
        assert_eq!(again.image_path, preview.image_path);
    }

    struct Claimed<'a> {
        name: &'a str,
        data: &'a [u8],
        method: u16,
        compressed_size: u32,
        uncompressed_size: u32,
        zip64_uncompressed: Option<u64>,
    }

    fn build_claimed_zip(entries: &[Claimed<'_>]) -> Vec<u8> {
        let mut local = Vec::new();
        let mut central = Vec::new();
        for entry in entries {
            let name = entry.name.as_bytes();
            let offset = u32::try_from(local.len()).unwrap();
            let flags = 0x0800u16;
            local.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
            local.extend_from_slice(&20u16.to_le_bytes());
            local.extend_from_slice(&flags.to_le_bytes());
            local.extend_from_slice(&entry.method.to_le_bytes());
            local.extend_from_slice(&0u16.to_le_bytes());
            local.extend_from_slice(&0u16.to_le_bytes());
            local.extend_from_slice(&0u32.to_le_bytes());
            let stored = u32::try_from(entry.data.len()).unwrap();
            local.extend_from_slice(&stored.to_le_bytes());
            local.extend_from_slice(&stored.to_le_bytes());
            local.extend_from_slice(&u16::try_from(name.len()).unwrap().to_le_bytes());
            local.extend_from_slice(&0u16.to_le_bytes());
            local.extend_from_slice(name);
            local.extend_from_slice(entry.data);

            let mut extra = Vec::new();
            let (compressed_field, uncompressed_field) =
                if let Some(expanded) = entry.zip64_uncompressed {
                    extra.extend_from_slice(&1u16.to_le_bytes());
                    extra.extend_from_slice(&8u16.to_le_bytes());
                    extra.extend_from_slice(&expanded.to_le_bytes());
                    (entry.compressed_size, u32::MAX)
                } else {
                    (entry.compressed_size, entry.uncompressed_size)
                };
            central.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
            central.extend_from_slice(&0x0314u16.to_le_bytes());
            central.extend_from_slice(&20u16.to_le_bytes());
            central.extend_from_slice(&flags.to_le_bytes());
            central.extend_from_slice(&entry.method.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u32.to_le_bytes());
            central.extend_from_slice(&compressed_field.to_le_bytes());
            central.extend_from_slice(&uncompressed_field.to_le_bytes());
            central.extend_from_slice(&u16::try_from(name.len()).unwrap().to_le_bytes());
            central.extend_from_slice(&u16::try_from(extra.len()).unwrap().to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&(0o100644u32 << 16).to_le_bytes());
            central.extend_from_slice(&offset.to_le_bytes());
            central.extend_from_slice(name);
            central.extend_from_slice(&extra);
        }
        let cd_offset = u32::try_from(local.len()).unwrap();
        let cd_size = u32::try_from(central.len()).unwrap();
        let mut out = local;
        out.extend_from_slice(&central);
        out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        let count = u16::try_from(entries.len()).unwrap();
        out.extend_from_slice(&count.to_le_bytes());
        out.extend_from_slice(&count.to_le_bytes());
        out.extend_from_slice(&cd_size.to_le_bytes());
        out.extend_from_slice(&cd_offset.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out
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
