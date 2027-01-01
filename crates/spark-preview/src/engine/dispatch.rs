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

#[allow(dead_code)]
pub(super) enum RichKind {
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

#[allow(dead_code)]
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

pub(super) fn extension(path: &Path) -> String {
    path.extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
}

pub(super) fn classify(ext: &str) -> Option<RichKind> {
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

pub(super) fn preview_raster(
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

pub(super) fn preview_pdf(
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
pub(super) fn pdf_preview(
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

pub(super) fn preview_quicklook(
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

pub(super) fn ql_noun(ext: &str) -> &'static str {
    match ext {
        "ttf" | "otf" | "ttc" | "woff" | "woff2" => "font",
        "usdz" => "model",
        _ => "document",
    }
}
