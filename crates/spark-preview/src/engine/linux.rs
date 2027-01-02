//! Linux (GNOME) preview backend combining Freedesktop thumbnail cache and bounded CLI tools.
//!
//! Supports:
//! - PDF page rasterization via `pdftoppm -png -f <p> -l <p> -singlefile -scale-to 1024`
//!   with `mutool draw` and Freedesktop page-1 thumbnail cache fallback.
//! - Freedesktop Thumbnail Cache (`~/.cache/thumbnails/{large,normal}/<md5(file_uri)>.png`)
//!   with `rsvg-convert` and `gdk-pixbuf-thumbnailer` fallbacks under strict timeouts.

#[cfg(target_os = "linux")]
use std::path::{Path, PathBuf};

#[cfg(target_os = "linux")]
use super::linux_cache::PNG_SIGNATURE;
pub(crate) use super::linux_cache::{
    file_uri_from_bytes, freedesktop_file_uri, freedesktop_thumbnail_filename,
    lookup_freedesktop_thumbnail_in, md5_hex,
};
#[cfg(target_os = "linux")]
use super::{
    PREVIEW_EDGE, RENDER_TIMEOUT, atomic_write, cache_path, pdf_page_count, png_dimensions,
    png_file_dimensions, read_png_file, run_command, temp_preview_path,
};

#[cfg(target_os = "linux")]
pub(super) fn freedesktop_thumbnail_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Some(cache) = dirs::cache_dir() {
        roots.push(cache.join("thumbnails"));
    }
    if let Some(home) = dirs::home_dir() {
        let fallback = home.join(".cache").join("thumbnails");
        if !roots.contains(&fallback) {
            roots.push(fallback);
        }
    }
    roots
}

#[cfg(target_os = "linux")]
pub(super) fn freedesktop_cached_thumbnail(path: &Path) -> Option<Vec<u8>> {
    lookup_freedesktop_thumbnail_in(&freedesktop_thumbnail_roots(), path)
}

#[cfg(target_os = "linux")]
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
    let bytes = pdftoppm_scaled_page(path, clamped)
        .or_else(|| super::mutool_page(path, clamped))
        .or_else(|| {
            (clamped == 1)
                .then(|| freedesktop_cached_thumbnail(path))
                .flatten()
        })?;
    if !bytes.starts_with(PNG_SIGNATURE) || !atomic_write(&dest, &bytes) {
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

#[cfg(any(target_os = "linux", test))]
pub(crate) fn pdftoppm_scaled_args<'a>(
    page_text: &'a str,
    scale_text: &'a str,
    path_text: &'a str,
    prefix_text: &'a str,
) -> [&'a str; 11] {
    [
        "-png",
        "-f",
        page_text,
        "-l",
        page_text,
        "-singlefile",
        "-scale-to",
        scale_text,
        "--",
        path_text,
        prefix_text,
    ]
}

#[cfg(any(target_os = "linux", test))]
pub(crate) fn rsvg_convert_preview_args<'a>(
    edge: &'a str,
    dest_text: &'a str,
    path_text: &'a str,
) -> [&'a str; 11] {
    [
        "-w",
        edge,
        "-h",
        edge,
        "--keep-aspect-ratio",
        "-f",
        "png",
        "-o",
        dest_text,
        "--",
        path_text,
    ]
}

#[cfg(any(target_os = "linux", test))]
pub(crate) fn gdk_pixbuf_thumbnailer_args<'a>(
    edge: &'a str,
    path_text: &'a str,
    dest_text: &'a str,
) -> [&'a str; 5] {
    ["-s", edge, "--", path_text, dest_text]
}

#[cfg(target_os = "linux")]
fn pdftoppm_scaled_page(path: &Path, page: u32) -> Option<Vec<u8>> {
    let dest = temp_preview_path("png");
    let prefix = dest.with_extension("");
    let page_text = page.to_string();
    let scale_text = PREVIEW_EDGE.to_string();
    let prefix_text = prefix.to_string_lossy();
    let path_text = path.to_string_lossy();
    let args = pdftoppm_scaled_args(
        page_text.as_str(),
        scale_text.as_str(),
        path_text.as_ref(),
        prefix_text.as_ref(),
    );
    let output = run_command("pdftoppm", &args, RENDER_TIMEOUT);
    let png_path = prefix.with_extension("png");
    let bytes = read_png_file(&png_path);
    let _ = std::fs::remove_file(&png_path);
    let _ = std::fs::remove_file(&dest);
    output
        .is_some_and(|out| out.status.success())
        .then_some(bytes)
        .flatten()
}

#[cfg(target_os = "linux")]
pub(super) fn thumbnail_png(path: &Path) -> Option<Vec<u8>> {
    if let Some(cached) = freedesktop_cached_thumbnail(path) {
        return Some(cached);
    }
    let is_svg = path
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("svg"));
    if is_svg {
        rsvg_convert_png(path).or_else(|| gdk_pixbuf_thumbnailer_png(path))
    } else {
        gdk_pixbuf_thumbnailer_png(path)
    }
}

#[cfg(target_os = "linux")]
fn rsvg_convert_png(path: &Path) -> Option<Vec<u8>> {
    let dest = temp_preview_path("png");
    let edge = PREVIEW_EDGE.to_string();
    let dest_text = dest.to_string_lossy();
    let path_text = path.to_string_lossy();
    let args = rsvg_convert_preview_args(edge.as_str(), dest_text.as_ref(), path_text.as_ref());
    let output = run_command("rsvg-convert", &args, RENDER_TIMEOUT);
    let bytes = read_png_file(&dest);
    let _ = std::fs::remove_file(&dest);
    output
        .is_some_and(|out| out.status.success())
        .then_some(bytes)
        .flatten()
}

#[cfg(target_os = "linux")]
fn gdk_pixbuf_thumbnailer_png(path: &Path) -> Option<Vec<u8>> {
    let dest = temp_preview_path("png");
    let edge = PREVIEW_EDGE.to_string();
    let dest_text = dest.to_string_lossy();
    let path_text = path.to_string_lossy();
    let args = gdk_pixbuf_thumbnailer_args(edge.as_str(), path_text.as_ref(), dest_text.as_ref());
    let output = run_command("gdk-pixbuf-thumbnailer", &args, RENDER_TIMEOUT);
    let bytes = read_png_file(&dest);
    let _ = std::fs::remove_file(&dest);
    output
        .is_some_and(|out| out.status.success())
        .then_some(bytes)
        .flatten()
}
