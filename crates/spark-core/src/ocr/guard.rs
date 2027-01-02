//! OCR input validation, special-file/symlink guards, and image header pixel-bomb limits.

use std::fs::{File, FileType};
use std::io::{self, Read};
use std::path::{Component, Path};

use super::cache::OcrCacheKey;

pub(crate) const MAX_OCR_IMAGE_BYTES: u64 = 32 * 1024 * 1024;
#[cfg(target_os = "macos")]
pub(crate) const MAX_RAW_PASTEBOARD_BYTES: usize = 128 * 1024 * 1024;
pub(crate) const MAX_OCR_IMAGE_DIMENSION: u32 = 16_384;
pub(crate) const MAX_OCR_IMAGE_PIXELS: u64 = 64_000_000;
#[cfg(any(target_os = "linux", target_os = "windows", test))]
pub(crate) const MAX_OCR_STDOUT_BYTES: usize = 4 * 1024 * 1024;
#[cfg(any(target_os = "linux", target_os = "windows", test))]
pub(crate) const MAX_OCR_STDERR_BYTES: usize = 64 * 1024;
const MAX_SYMLINK_HOPS: usize = 16;
const MAX_PATH_BYTES: usize = 4_096;
const MAX_PATH_DEPTH: usize = 128;

pub(crate) const fn dimensions_within_ocr_bounds(width: u32, height: u32) -> bool {
    if width == 0 || height == 0 {
        return false;
    }
    if width > MAX_OCR_IMAGE_DIMENSION || height > MAX_OCR_IMAGE_DIMENSION {
        return false;
    }
    match (width as u64).checked_mul(height as u64) {
        Some(pixels) => pixels <= MAX_OCR_IMAGE_PIXELS,
        None => false,
    }
}

/// Validates an image file before passing it to Apple Vision, Windows OCR, or Tesseract.
///
/// Rejects missing paths, directories, FIFOs, character/block devices (`/dev/zero`), sockets,
/// symlink loops, Windows device names, empty/oversized files (`> 32 MiB`), and pixel bombs.
pub(crate) fn validate_ocr_image_path(path: &Path) -> anyhow::Result<OcrCacheKey> {
    validate_lexical_path(path)?;
    let mut current = path.to_path_buf();
    let mut resolved = None;
    for hop in 0..=MAX_SYMLINK_HOPS {
        validate_lexical_path(&current)?;
        if is_pseudo_stream_path(&current) || is_windows_device_path(&current) {
            anyhow::bail!("image path is a special device or virtual stream");
        }
        let sym_meta = match std::fs::symlink_metadata(&current) {
            Ok(meta) => meta,
            Err(err) if err.kind() == io::ErrorKind::NotFound => {
                anyhow::bail!("image file does not exist: {}", path.display());
            }
            Err(err) => {
                anyhow::bail!("unable to inspect image file {}: {err}", path.display());
            }
        };
        let ft = sym_meta.file_type();
        if is_special_file_type(&ft) {
            anyhow::bail!("image path is a special device, FIFO, or socket");
        }
        if ft.is_symlink() {
            if hop >= MAX_SYMLINK_HOPS {
                anyhow::bail!("image path exceeds symlink recursion limit");
            }
            let target = std::fs::read_link(&current)
                .map_err(|err| anyhow::anyhow!("unable to resolve image symlink: {err}"))?;
            current = if target.is_absolute() {
                target
            } else {
                current
                    .parent()
                    .unwrap_or_else(|| Path::new("."))
                    .join(target)
            };
            continue;
        }
        if !sym_meta.is_file() {
            anyhow::bail!("image file does not exist: {}", path.display());
        }
        resolved = Some(current);
        break;
    }
    let Some(resolved_path) = resolved else {
        anyhow::bail!("image path exceeds symlink recursion limit");
    };

    let file = File::open(&resolved_path)
        .map_err(|err| anyhow::anyhow!("unable to open image file: {err}"))?;
    let meta = file
        .metadata()
        .map_err(|err| anyhow::anyhow!("unable to stat opened image file: {err}"))?;
    if is_special_file_type(&meta.file_type()) || !meta.is_file() {
        anyhow::bail!("opened image descriptor is not a regular file");
    }
    if meta.len() == 0 {
        anyhow::bail!("image file is empty");
    }
    if meta.len() > MAX_OCR_IMAGE_BYTES {
        anyhow::bail!(
            "image file exceeds {} MiB OCR safety limit ({} bytes)",
            MAX_OCR_IMAGE_BYTES / (1024 * 1024),
            meta.len()
        );
    }

    let mut prefix = Vec::with_capacity(meta.len().min(64 * 1024) as usize);
    file.take(64 * 1024)
        .read_to_end(&mut prefix)
        .map_err(|err| anyhow::anyhow!("failed to read image header: {err}"))?;
    if let Some((width, height)) = probe_image_dimensions(&prefix)
        && !dimensions_within_ocr_bounds(width, height)
    {
        anyhow::bail!("image dimensions {width}x{height} exceed OCR pixel safety limit");
    }

    Ok(OcrCacheKey::from_metadata(resolved_path, &meta))
}

#[cfg_attr(
    not(any(target_os = "macos", target_os = "linux", target_os = "windows", test)),
    allow(dead_code)
)]
pub(crate) fn validate_clipboard_png_bytes(bytes: Vec<u8>) -> Option<(Vec<u8>, u32, u32)> {
    if bytes.is_empty() || (bytes.len() as u64) > MAX_OCR_IMAGE_BYTES {
        return None;
    }
    let (width, height) = super::png_dimensions(&bytes)?;
    if !dimensions_within_ocr_bounds(width, height) {
        return None;
    }
    Some((bytes, width, height))
}

/// Probes pixel dimensions from PNG, GIF, BMP, WebP, or JPEG headers without decoding pixels.
pub(crate) fn probe_image_dimensions(data: &[u8]) -> Option<(u32, u32)> {
    super::png_dimensions(data)
        .or_else(|| gif_dimensions(data))
        .or_else(|| bmp_dimensions(data))
        .or_else(|| webp_dimensions(data))
        .or_else(|| jpeg_dimensions(data))
}

fn gif_dimensions(data: &[u8]) -> Option<(u32, u32)> {
    if data.len() < 10 || (&data[..6] != b"GIF87a" && &data[..6] != b"GIF89a") {
        return None;
    }
    let w = u32::from(u16::from_le_bytes([data[6], data[7]]));
    let h = u32::from(u16::from_le_bytes([data[8], data[9]]));
    (w > 0 && h > 0).then_some((w, h))
}

fn bmp_dimensions(data: &[u8]) -> Option<(u32, u32)> {
    if data.len() < 26 || &data[..2] != b"BM" {
        return None;
    }
    let header = u32::from_le_bytes(data[14..18].try_into().ok()?);
    if header == 12 {
        let w = u32::from(u16::from_le_bytes([data[18], data[19]]));
        let h = u32::from(u16::from_le_bytes([data[20], data[21]]));
        return (w > 0 && h > 0).then_some((w, h));
    }
    let w = i32::from_le_bytes(data[18..22].try_into().ok()?).unsigned_abs();
    let h = i32::from_le_bytes(data[22..26].try_into().ok()?).unsigned_abs();
    (w > 0 && h > 0).then_some((w, h))
}

fn webp_dimensions(data: &[u8]) -> Option<(u32, u32)> {
    if data.len() < 30 || &data[..4] != b"RIFF" || &data[8..12] != b"WEBP" {
        return None;
    }
    let tag = &data[12..16];
    let payload = 20usize;
    if tag == b"VP8X" && data.len() >= payload + 10 {
        let w =
            1 + u32::from_le_bytes([data[payload + 4], data[payload + 5], data[payload + 6], 0]);
        let h =
            1 + u32::from_le_bytes([data[payload + 7], data[payload + 8], data[payload + 9], 0]);
        return (w > 0 && h > 0).then_some((w, h));
    }
    if tag == b"VP8L" && data.len() >= payload + 5 && data[payload] == 0x2f {
        let bits = u32::from_le_bytes(data[payload + 1..payload + 5].try_into().ok()?);
        return Some(((bits & 0x3fff) + 1, ((bits >> 14) & 0x3fff) + 1));
    }
    None
}

fn jpeg_dimensions(data: &[u8]) -> Option<(u32, u32)> {
    if data.len() < 4 || data[0] != 0xff || data[1] != 0xd8 {
        return None;
    }
    let mut idx = 2usize;
    while idx + 1 < data.len() {
        if data[idx] != 0xff {
            return None;
        }
        while idx < data.len() && data[idx] == 0xff {
            idx += 1;
        }
        let marker = *data.get(idx)?;
        idx += 1;
        if marker == 0x01 || marker == 0xd8 || (0xd0..=0xd9).contains(&marker) {
            continue;
        }
        let len = usize::from(u16::from_be_bytes([*data.get(idx)?, *data.get(idx + 1)?]));
        if len < 2 || idx.checked_add(len)? > data.len() {
            return None;
        }
        if matches!(
            marker,
            0xc0..=0xc3 | 0xc5..=0xc7 | 0xc9..=0xcb | 0xcd..=0xcf
        ) && len >= 7
        {
            let h = u32::from(u16::from_be_bytes([data[idx + 3], data[idx + 4]]));
            let w = u32::from(u16::from_be_bytes([data[idx + 5], data[idx + 6]]));
            return (w > 0 && h > 0).then_some((w, h));
        }
        if marker == 0xda {
            return None;
        }
        idx += len;
    }
    None
}

fn validate_lexical_path(path: &Path) -> anyhow::Result<()> {
    let raw = path.as_os_str();
    if raw.is_empty() {
        anyhow::bail!("image file path is empty");
    }
    let encoded = raw.as_encoded_bytes();
    if encoded.len() > MAX_PATH_BYTES || encoded.contains(&0) {
        anyhow::bail!("image file path is invalid or exceeds length limit");
    }
    let depth = path
        .components()
        .filter(|c| matches!(c, Component::Normal(_)))
        .count();
    if depth > MAX_PATH_DEPTH {
        anyhow::bail!("image file path nesting exceeds safety limit");
    }
    Ok(())
}

pub(crate) fn is_special_file_type(ft: &FileType) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::FileTypeExt;
        ft.is_fifo() || ft.is_char_device() || ft.is_block_device() || ft.is_socket()
    }
    #[cfg(not(unix))]
    {
        let _ = ft;
        false
    }
}

pub(crate) fn is_pseudo_stream_path(path: &Path) -> bool {
    let text = path.to_string_lossy();
    text == "/proc"
        || text.starts_with("/proc/")
        || text == "/sys"
        || text.starts_with("/sys/")
        || text == "/dev/fd"
        || text.starts_with("/dev/fd/")
}

pub(crate) fn is_windows_device_path(path: &Path) -> bool {
    let raw = path.to_string_lossy();
    if raw.starts_with(r"\\.\") || raw.starts_with("//./") {
        return true;
    }
    let lower = raw.to_ascii_lowercase();
    if lower.starts_with(r"\\?\pipe\") || lower.starts_with("//?/pipe/") {
        return true;
    }
    let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
        return false;
    };
    let stem = name
        .split(['.', ':'])
        .next()
        .unwrap_or(name)
        .trim_end_matches(' ');
    matches!(
        stem.to_ascii_uppercase().as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "CONIN$"
            | "CONOUT$"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    )
}
