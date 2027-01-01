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

pub(super) fn preview_media(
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

pub(super) fn preview_zip(
    path: &Path,
    display_path: String,
    name: String,
    total_bytes: u64,
) -> FilePreview {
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

pub(super) fn binary_preview(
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

pub(super) fn image_summary(label: &str, width: u32, height: u32, bytes: u64) -> String {
    let size = format_byte_size(bytes);
    if width > 0 && height > 0 {
        format!("{label} image · {width} × {height} · {size}")
    } else {
        format!("{label} image · {size}")
    }
}

pub(super) fn media_summary(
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

pub(super) fn format_duration(duration_ms: u64) -> String {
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
