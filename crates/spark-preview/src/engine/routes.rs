use std::path::Path;

use super::*;

const OS_MACOS_EXTENSIONS: &[&str] = &[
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
    OS_MACOS_EXTENSIONS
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
    use super::{RichKind, classify, os_macos_extensions, portable_extensions};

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
            let on_os = os_macos_extensions().contains(ext);
            let on_portable = portable_extensions().contains(ext);
            match kind {
                RichKind::Raster(_) | RichKind::Font | RichKind::Zip => {
                    assert!(!on_os && !on_portable, "{ext}");
                }
                RichKind::QlImage | RichKind::QlOther => {
                    assert!(on_os && !on_portable, "{ext}");
                }
                RichKind::Office
                | RichKind::Pdf
                | RichKind::Svg
                | RichKind::Decoded(_)
                | RichKind::Video
                | RichKind::Audio => {
                    assert!(on_os && on_portable, "{ext}");
                }
            }
        }
        assert!(classify("rs").is_none());
    }
}
