//! Windows Shell thumbnail extraction (`IShellItemImageFactory::GetImage`) and bitmap helpers.

#[cfg(target_os = "windows")]
use std::path::Path;

use super::{MAX_IMAGE_PIXELS, encode_png, fit_preview_edge};
#[cfg(target_os = "windows")]
use super::{
    PREVIEW_EDGE, RENDER_TIMEOUT, atomic_write, cache_path, pdf_page_count, png_dimensions,
    png_file_dimensions, rasterize_pdf, windows_com,
};

/// Normalizes a path for Win32 `SHCreateItemFromParsingName`, stripping `\\?\` verbatim prefixes.
#[cfg_attr(not(any(target_os = "windows", test)), allow(dead_code))]
pub(crate) fn win32_parsing_path(raw: &str) -> String {
    let trimmed = if let Some(unc) = raw.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{unc}")
    } else if let Some(rest) = raw.strip_prefix(r"\\?\") {
        rest.to_string()
    } else {
        raw.to_string()
    };
    trimmed.replace('/', r"\")
}

/// Encodes a path string as NUL-terminated UTF-16LE, rejecting embedded NUL code units.
#[cfg_attr(not(any(target_os = "windows", test)), allow(dead_code))]
pub(crate) fn encode_wide_nul(text: &str) -> Option<Vec<u16>> {
    if text.is_empty() || text.contains('\0') {
        return None;
    }
    let mut wide: Vec<u16> = text.encode_utf16().collect();
    wide.push(0);
    Some(wide)
}

/// Converts a top-down 32-bpp `BGRA` / `BGR0` Win32 DIB buffer into a size-fitted PNG.
#[cfg_attr(not(any(target_os = "windows", test)), allow(dead_code))]
pub(crate) fn bgra_bitmap_to_rgba_png(width: u32, height: u32, bgra: &[u8]) -> Option<Vec<u8>> {
    if width == 0 || height == 0 || width > 4096 || height > 4096 {
        return None;
    }
    let pixels = u64::from(width).checked_mul(u64::from(height))?;
    if pixels > MAX_IMAGE_PIXELS {
        return None;
    }
    let expected_bytes = usize::try_from(pixels.checked_mul(4)?).ok()?;
    if bgra.len() != expected_bytes {
        return None;
    }
    let pixels_bgra = bgra.as_chunks::<4>().0;
    let has_alpha = pixels_bgra.iter().any(|px| px[3] != 0);
    let mut rgba = Vec::with_capacity(expected_bytes);
    for px in pixels_bgra {
        rgba.push(px[2]);
        rgba.push(px[1]);
        rgba.push(px[0]);
        rgba.push(if has_alpha { px[3] } else { 0xff });
    }
    let image = image::RgbaImage::from_raw(width, height, rgba)?;
    let fitted = fit_preview_edge(image::DynamicImage::ImageRgba8(image));
    encode_png(&fitted)
}

#[cfg(target_os = "windows")]
pub(super) fn pdf_preview(path: &Path, page: u32) -> Option<(u32, u32, String, u32, u32)> {
    let count = pdf_page_count(path).unwrap_or(0);
    let clamped = if page == 0 {
        1
    } else if count == 0 {
        page
    } else {
        page.clamp(1, count)
    };
    let dest = cache_path(path, clamped).ok()?;
    if std::fs::metadata(&dest).is_ok() {
        let (width, height) = png_file_dimensions(&dest).unwrap_or((0, 0));
        return Some((
            clamped,
            count,
            dest.to_string_lossy().into_owned(),
            width,
            height,
        ));
    }
    let bytes = if clamped == 1 {
        shell_thumbnail_png(path).or_else(|| rasterize_pdf(path, 1))?
    } else {
        rasterize_pdf(path, clamped)?
    };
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

#[cfg(target_os = "windows")]
pub(super) fn shell_thumbnail_png(path: &Path) -> Option<Vec<u8>> {
    let target = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    std::thread::Builder::new()
        .name("spark-win-thumb".to_string())
        .spawn(move || {
            let _ = tx.send(windows_com::extract_shell_thumbnail(&target, PREVIEW_EDGE));
        })
        .ok()?;
    rx.recv_timeout(RENDER_TIMEOUT).ok().flatten()
}
