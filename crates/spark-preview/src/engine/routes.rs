use std::path::Path;

use super::*;

const OS_RICH_EXTENSIONS: &[&str] = &[
    "pdf", "svg", "tiff", "tif", "ico", "tga", "heic", "heif", "avif", "psd", "icns", "doc", "xls",
    "ppt", "pages", "numbers", "key", "rtf", "usdz", "woff", "woff2", "docx", "pptx", "xlsx",
    "odt", "epub", "mp4", "mov", "m4v", "mkv", "webm", "avi", "mp3", "m4a", "wav", "flac", "aac",
    "ogg", "opus",
];

const PORTABLE_EXTENSIONS: &[&str] = &[
    "pdf", "svg", "tiff", "tif", "ico", "tga", "docx", "pptx", "xlsx", "odt", "epub", "mp4", "mov",
    "m4v", "mkv", "webm", "avi", "mp3", "m4a", "wav", "flac", "aac", "ogg", "opus",
];

pub(crate) fn os_macos_extensions() -> &'static [&'static str] {
    OS_RICH_EXTENSIONS
}

pub(crate) fn os_linux_extensions() -> &'static [&'static str] {
    OS_RICH_EXTENSIONS
}

pub(crate) fn os_windows_extensions() -> &'static [&'static str] {
    OS_RICH_EXTENSIONS
}

pub(crate) fn portable_extensions() -> &'static [&'static str] {
    PORTABLE_EXTENSIONS
}

pub(crate) fn render_os_macos(path: &Path, page: u32) -> Option<FilePreview> {
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (path, page);
        None
    }
    #[cfg(target_os = "macos")]
    {
        render_os_macos_native(path, page)
    }
}

pub(crate) fn render_os_linux(path: &Path, page: u32) -> Option<FilePreview> {
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (path, page);
        None
    }
    #[cfg(target_os = "linux")]
    {
        render_os_linux_native(path, page)
    }
}

pub(crate) fn render_os_windows(path: &Path, page: u32) -> Option<FilePreview> {
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (path, page);
        None
    }
    #[cfg(target_os = "windows")]
    {
        render_os_windows_native(path, page)
    }
}

#[cfg(target_os = "macos")]
fn render_os_macos_native(path: &Path, page: u32) -> Option<FilePreview> {
    let (display_path, name, total_bytes, is_dir) = preview_parts(path)?;
    if is_dir {
        return None;
    }
    match classify(&extension(path))? {
        RichKind::Pdf => preview_pdf(path, display_path, name, total_bytes, page),
        RichKind::Svg => preview_svg(path, display_path, name, total_bytes),
        RichKind::Decoded(label) => {
            preview_decoded_image(path, display_path, name, total_bytes, label)
        }
        RichKind::QlImage => preview_quicklook(path, display_path, name, total_bytes, true),
        RichKind::QlOther | RichKind::Office => {
            preview_quicklook(path, display_path, name, total_bytes, false)
        }
        RichKind::Video => Some(preview_media(path, display_path, name, total_bytes, true)),
        RichKind::Audio => Some(preview_media(path, display_path, name, total_bytes, false)),
        RichKind::Raster(_) | RichKind::Font | RichKind::Zip => None,
    }
}

#[cfg(target_os = "linux")]
fn render_os_linux_native(path: &Path, page: u32) -> Option<FilePreview> {
    let (display_path, name, total_bytes, is_dir) = preview_parts(path)?;
    if is_dir {
        return None;
    }
    match classify(&extension(path))? {
        RichKind::Pdf => {
            if total_bytes > MAX_PDF_BYTES {
                return Some(pdf_oversize_preview(display_path, name, total_bytes));
            }
            let rendered = linux::pdf_preview(path, page)?;
            Some(pdf_preview(
                display_path,
                name,
                total_bytes,
                rendered.0,
                rendered.1,
                rendered.2,
                rendered.3,
                rendered.4,
            ))
        }
        RichKind::Svg => preview_svg(path, display_path, name, total_bytes),
        RichKind::Decoded(label) => {
            preview_decoded_image(path, display_path, name, total_bytes, label)
        }
        RichKind::QlImage => preview_quicklook(path, display_path, name, total_bytes, true),
        RichKind::QlOther => preview_quicklook(path, display_path, name, total_bytes, false),
        RichKind::Office => {
            // Prefer Freedesktop thumbnail cache when GNOME/LibreOffice already rendered a page;
            // otherwise return None so `builtin:portable-docs` extracts structured Markdown text.
            let cached = cached_render(path, 0, || linux::freedesktop_cached_thumbnail(path))?;
            let (width, height) = png_file_dimensions(&cached).unwrap_or((0, 0));
            let ext = extension(path);
            let label = ext.to_ascii_uppercase();
            Some(FilePreview {
                path: display_path,
                name,
                kind: "quicklook".to_string(),
                language: ext.clone(),
                summary: format!(
                    "{label} {} · {}",
                    ql_noun(&ext),
                    format_byte_size(total_bytes)
                ),
                image_path: cached.to_string_lossy().into_owned(),
                width,
                height,
                ..FilePreview::default()
            })
        }
        RichKind::Video => Some(preview_media(path, display_path, name, total_bytes, true)),
        RichKind::Audio => Some(preview_media(path, display_path, name, total_bytes, false)),
        RichKind::Raster(_) | RichKind::Font | RichKind::Zip => None,
    }
}

#[cfg(target_os = "windows")]
fn render_os_windows_native(path: &Path, page: u32) -> Option<FilePreview> {
    let (display_path, name, total_bytes, is_dir) = preview_parts(path)?;
    if is_dir {
        return None;
    }
    match classify(&extension(path))? {
        RichKind::Pdf => {
            if total_bytes > MAX_PDF_BYTES {
                return Some(pdf_oversize_preview(display_path, name, total_bytes));
            }
            let rendered = windows::pdf_preview(path, page)?;
            Some(pdf_preview(
                display_path,
                name,
                total_bytes,
                rendered.0,
                rendered.1,
                rendered.2,
                rendered.3,
                rendered.4,
            ))
        }
        RichKind::Svg => preview_svg(path, display_path, name, total_bytes),
        RichKind::Decoded(label) => {
            preview_decoded_image(path, display_path.clone(), name.clone(), total_bytes, label)
                .or_else(|| preview_quicklook(path, display_path, name, total_bytes, true))
        }
        RichKind::QlImage => preview_quicklook(path, display_path, name, total_bytes, true),
        RichKind::QlOther | RichKind::Office => {
            preview_quicklook(path, display_path, name, total_bytes, false)
        }
        RichKind::Video => Some(preview_media(path, display_path, name, total_bytes, true)),
        RichKind::Audio => Some(preview_media(path, display_path, name, total_bytes, false)),
        RichKind::Raster(_) | RichKind::Font | RichKind::Zip => None,
    }
}

pub(crate) fn render_portable(path: &Path, page: u32) -> Option<FilePreview> {
    let (display_path, name, total_bytes, is_dir) = preview_parts(path)?;
    if is_dir {
        return None;
    }
    match classify(&extension(path))? {
        RichKind::Pdf => portable_pdf(path, display_path, name, total_bytes, page),
        RichKind::Svg => preview_svg(path, display_path, name, total_bytes),
        RichKind::Decoded(label) => {
            preview_decoded_image(path, display_path, name, total_bytes, label)
        }
        RichKind::Office => preview_office(path, display_path, name, total_bytes),
        RichKind::Video => Some(preview_media(path, display_path, name, total_bytes, true)),
        RichKind::Audio => Some(preview_media(path, display_path, name, total_bytes, false)),
        RichKind::Raster(_)
        | RichKind::Font
        | RichKind::Zip
        | RichKind::QlImage
        | RichKind::QlOther => None,
    }
}

pub(crate) fn render_core(path: &Path, page: u32) -> Option<FilePreview> {
    let _ = page;
    let (display_path, name, total_bytes, is_dir) = preview_parts(path)?;
    if is_dir {
        return Some(preview_directory(path, display_path, name));
    }
    match classify(&extension(path)) {
        Some(RichKind::Raster(label)) => {
            Some(preview_raster(path, display_path, name, total_bytes, label))
        }
        Some(RichKind::Font) => preview_font(path, display_path.clone(), name.clone(), total_bytes)
            .or_else(|| Some(preview_file(path, display_path, name, total_bytes))),
        Some(RichKind::Zip) => Some(preview_zip(path, display_path, name, total_bytes)),
        _ => Some(preview_file(path, display_path, name, total_bytes)),
    }
}

fn preview_parts(path: &Path) -> Option<(String, String, u64, bool)> {
    let metadata = std::fs::metadata(path).ok()?;
    let display_path = path.to_string_lossy().into_owned();
    let name = path
        .file_name()
        .map(|item| item.to_string_lossy().into_owned())
        .filter(|item| !item.is_empty())
        .unwrap_or_else(|| display_path.clone());
    Some((display_path, name, metadata.len(), metadata.is_dir()))
}

#[cfg(not(target_os = "macos"))]
fn portable_pdf(
    path: &Path,
    display_path: String,
    name: String,
    total_bytes: u64,
    page: u32,
) -> Option<FilePreview> {
    preview_pdf(path, display_path, name, total_bytes, page)
}

#[cfg(target_os = "macos")]
fn portable_pdf(
    path: &Path,
    display_path: String,
    name: String,
    total_bytes: u64,
    page: u32,
) -> Option<FilePreview> {
    let _ = (path, display_path, name, total_bytes, page);
    None
}

#[cfg(test)]
mod extension_coverage {
    use super::{
        RichKind, classify, os_linux_extensions, os_macos_extensions, os_windows_extensions,
        portable_extensions,
    };

    const CLASSIFIED: &[&str] = &[
        "png", "jpg", "jpeg", "webp", "gif", "bmp", "tiff", "tif", "ico", "tga", "svg", "ttf",
        "otf", "ttc", "pdf", "docx", "pptx", "xlsx", "odt", "epub", "heic", "heif", "avif", "psd",
        "icns", "doc", "xls", "ppt", "pages", "numbers", "key", "rtf", "usdz", "woff", "woff2",
        "mp4", "mov", "m4v", "mkv", "webm", "avi", "mp3", "m4a", "wav", "flac", "aac", "ogg",
        "opus", "zip",
    ];

    #[test]
    fn extension_lists_follow_the_classifier() {
        for ext in CLASSIFIED {
            let kind = classify(ext).unwrap_or_else(|| panic!("missing {ext}"));
            let on_macos = os_macos_extensions().contains(ext);
            let on_linux = os_linux_extensions().contains(ext);
            let on_windows = os_windows_extensions().contains(ext);
            assert_eq!(on_macos, on_linux, "{ext}");
            assert_eq!(on_macos, on_windows, "{ext}");
            let on_portable = portable_extensions().contains(ext);
            match kind {
                RichKind::Raster(_) | RichKind::Font | RichKind::Zip => {
                    assert!(!on_macos && !on_portable, "{ext}");
                }
                RichKind::QlImage | RichKind::QlOther => {
                    assert!(on_macos && !on_portable, "{ext}");
                }
                RichKind::Office
                | RichKind::Pdf
                | RichKind::Svg
                | RichKind::Decoded(_)
                | RichKind::Video
                | RichKind::Audio => {
                    assert!(on_macos && on_portable, "{ext}");
                }
            }
        }
        assert!(classify("rs").is_none());
    }
}
