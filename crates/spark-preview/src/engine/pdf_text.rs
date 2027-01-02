#![allow(unused_imports)]
use std::io::Read;
use std::path::{Path, PathBuf};

#[cfg(not(target_os = "macos"))]
use super::fs_guard::{open_regular_file, safe_cli_path_arg};
use super::*;

#[cfg(not(target_os = "macos"))]
const MAX_PDF_SCAN_BYTES: u64 = 16 * 1024 * 1024;

pub(super) fn pdf_oversize_preview(
    display_path: String,
    name: String,
    total_bytes: u64,
) -> FilePreview {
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
pub(super) fn preview_pdf_portable(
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
pub(super) fn pdf_page_count(path: &Path) -> Option<u32> {
    pdfinfo_page_count(path).or_else(|| scan_pdf_pages(path))
}

#[cfg(not(target_os = "macos"))]
pub(super) fn pdfinfo_page_count(path: &Path) -> Option<u32> {
    let path_arg = safe_cli_path_arg(path);
    let output = run_command("pdfinfo", &[path_arg.as_ref()], PROBE_TIMEOUT)?;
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
pub(super) fn scan_pdf_pages(path: &Path) -> Option<u32> {
    let (file, _) = open_regular_file(path).ok()?;
    let mut reader = file.take(MAX_PDF_SCAN_BYTES);
    let mut window = [0u8; 32 + 32 * 1024];
    let mut carry_len = 0usize;
    let mut total = 0u32;
    loop {
        let read = reader.read(&mut window[carry_len..]).ok()?;
        if read == 0 {
            total = total.saturating_add(count_pdf_page_objects(&window[..carry_len]));
            break;
        }
        let filled = carry_len + read;
        let last = filled < window.len();
        let limit = if last {
            filled
        } else {
            filled.saturating_sub(32)
        };
        total = total.saturating_add(count_pdf_page_objects(&window[..limit]));
        if last {
            break;
        }
        carry_len = filled - limit;
        window.copy_within(limit..filled, 0);
    }
    Some(total).filter(|count| *count > 0)
}

#[cfg(not(target_os = "macos"))]
pub(super) fn count_pdf_page_objects(data: &[u8]) -> u32 {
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
pub(super) fn rasterize_pdf(path: &Path, page: u32) -> Option<Vec<u8>> {
    pdftoppm_page(path, page).or_else(|| mutool_page(path, page))
}

#[cfg(not(target_os = "macos"))]
pub(super) fn pdftoppm_page(path: &Path, page: u32) -> Option<Vec<u8>> {
    let dest = temp_preview_path("png");
    let prefix = dest.with_extension("");
    let page = page.to_string();
    let prefix_text = safe_cli_path_arg(&prefix);
    let path_text = safe_cli_path_arg(path);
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
            "--",
            path_text.as_ref(),
            prefix_text.as_ref(),
        ],
        RENDER_TIMEOUT,
    )?;
    let png_path = prefix.with_extension("png");
    let bytes = read_png_file(&png_path);
    let _ = std::fs::remove_file(&png_path);
    let _ = std::fs::remove_file(&dest);
    if output.status.success() { bytes } else { None }
}

#[cfg(not(target_os = "macos"))]
pub(super) fn mutool_page(path: &Path, page: u32) -> Option<Vec<u8>> {
    let dest = temp_preview_path("png");
    let dest_text = safe_cli_path_arg(&dest);
    let path_text = safe_cli_path_arg(path);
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
pub(super) fn pdftotext_page(path: &Path, page: u32) -> Option<String> {
    let page = page.to_string();
    let path_text = safe_cli_path_arg(path);
    let output = run_command(
        "pdftotext",
        &[
            "-f",
            page.as_str(),
            "-l",
            page.as_str(),
            "--",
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
pub(super) fn read_png_file(path: &Path) -> Option<Vec<u8>> {
    let (file, meta) = open_regular_file(path).ok()?;
    if meta.len() < 24 || meta.len() > MAX_DIRECT_IMAGE_BYTES {
        return None;
    }
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    file.take(MAX_DIRECT_IMAGE_BYTES + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() as u64 > MAX_DIRECT_IMAGE_BYTES {
        return None;
    }
    bytes.starts_with(b"\x89PNG\r\n\x1a\n").then_some(bytes)
}

#[cfg(not(target_os = "macos"))]
pub(super) fn temp_preview_path(ext: &str) -> PathBuf {
    use std::sync::atomic::{AtomicU64, Ordering};
    static SEQ: AtomicU64 = AtomicU64::new(1);
    let seq = SEQ.fetch_add(1, Ordering::Relaxed);
    cache_dir().join(format!("tmp-render-{}-{seq}.{ext}", std::process::id()))
}
