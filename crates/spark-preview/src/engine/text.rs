use std::borrow::Cow;
use std::io::Read;
use std::path::Path;

use super::detect_language;
use super::fs_guard::{DirChildState, inspect_dir_child, open_regular_file, verify_preview_target};
use crate::model::{FilePreview, PreviewDirEntry};

pub(crate) const MAX_PREVIEW_BYTES: usize = 32 * 1024;
pub(crate) const MAX_PREVIEW_LINES: usize = 180;
pub(crate) const MAX_PREVIEW_LINE_BYTES: usize = 4 * 1024;
pub(crate) const MAX_PREVIEW_DIR_ENTRIES: usize = 60;
pub(crate) const MAX_PREVIEW_DIR_SCAN: usize = 2_048;

pub(super) fn preview_directory(path: &Path, display_path: String, name: String) -> FilePreview {
    let verified = match verify_preview_target(path) {
        Ok(target) if target.metadata.is_dir() => target,
        Ok(_) => {
            return error_preview(
                display_path,
                name,
                "Cannot list directory: target is not a directory".to_string(),
            );
        }
        Err(reason) => return error_preview(display_path, name, reason),
    };
    let canonical_root = std::fs::canonicalize(&verified.resolved_path).ok();
    let read_dir = match std::fs::read_dir(&verified.resolved_path) {
        Ok(iter) => iter,
        Err(err) => {
            return error_preview(display_path, name, format!("Cannot list directory: {err}"));
        }
    };

    let mut all_entries: Vec<PreviewDirEntry> = Vec::new();
    let mut scan_capped = false;
    for entry in read_dir.flatten() {
        let child_name = entry.file_name().to_string_lossy().into_owned();
        if child_name.starts_with('.') {
            continue;
        }
        if all_entries.len() >= MAX_PREVIEW_DIR_SCAN {
            scan_capped = true;
            break;
        }
        let child_path = entry.path();
        let (is_dir, meta) = match inspect_dir_child(
            canonical_root.as_deref(),
            &child_path,
            entry.file_type().ok(),
        ) {
            DirChildState::Directory => (true, "Folder".to_string()),
            DirChildState::RegularFile(len) => (false, format_byte_size(len)),
            DirChildState::ExternalSymlink => (false, "External symlink".to_string()),
            DirChildState::BlockedSpecial => (false, "Special file".to_string()),
            DirChildState::BrokenOrUnreadable => (false, String::new()),
        };
        all_entries.push(PreviewDirEntry {
            name: child_name,
            path: child_path.to_string_lossy().into_owned(),
            is_dir,
            meta,
        });
    }

    all_entries.sort_by(|left, right| {
        right.is_dir.cmp(&left.is_dir).then_with(|| {
            left.name
                .to_ascii_lowercase()
                .cmp(&right.name.to_ascii_lowercase())
        })
    });

    let total = all_entries.len();
    let truncated = scan_capped || total > MAX_PREVIEW_DIR_ENTRIES;
    all_entries.truncate(MAX_PREVIEW_DIR_ENTRIES);

    let dir_count = all_entries.iter().filter(|e| e.is_dir).count();
    let file_count = all_entries.len().saturating_sub(dir_count);
    let summary = if total == 0 {
        "Empty folder".to_string()
    } else if scan_capped {
        format!("{total}+ items (showing first {MAX_PREVIEW_DIR_ENTRIES})")
    } else if truncated {
        format!("{total} items (showing first {MAX_PREVIEW_DIR_ENTRIES})")
    } else {
        format!("{total} items · {dir_count} folders, {file_count} files")
    };

    FilePreview {
        path: display_path,
        name,
        kind: "directory".to_string(),
        language: "directory".to_string(),
        summary,
        markdown: String::new(),
        entries: all_entries,
        truncated,
        ..Default::default()
    }
}

pub(super) fn preview_file(
    path: &Path,
    display_path: String,
    name: String,
    total_bytes: u64,
) -> FilePreview {
    let (mut file, opened_meta) = match open_regular_file(path) {
        Ok(pair) => pair,
        Err(err) => {
            return error_preview(display_path, name, format!("Cannot open file: {err}"));
        }
    };
    let effective_total = opened_meta.len().max(total_bytes);
    let cap_hint = effective_total.min(MAX_PREVIEW_BYTES as u64) as usize;
    let mut buffer = Vec::with_capacity(cap_hint.saturating_add(1));
    let mut reader = (&mut file).take((MAX_PREVIEW_BYTES + 1) as u64);
    if let Err(err) = reader.read_to_end(&mut buffer) {
        return error_preview(display_path, name, format!("Failed to read file: {err}"));
    }

    let mut truncated =
        buffer.len() > MAX_PREVIEW_BYTES || effective_total > MAX_PREVIEW_BYTES as u64;
    if buffer.len() > MAX_PREVIEW_BYTES {
        buffer.truncate(MAX_PREVIEW_BYTES);
    }

    let probe_len = buffer.len().min(8 * 1024);
    if buffer[..probe_len].contains(&0) {
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| format!(".{e}"))
            .unwrap_or_else(|| "binary".to_string());
        return FilePreview {
            path: display_path,
            name,
            kind: "binary".to_string(),
            language: ext.clone(),
            summary: format!(
                "Binary file · {} · {ext}",
                format_byte_size(effective_total)
            ),
            ..Default::default()
        };
    }

    let raw_text = decode_preview_utf8(&buffer, truncated);
    let raw_str = if truncated {
        trim_dangling_cluster_tail(&raw_text)
    } else {
        raw_text.as_ref()
    };

    let mut lines: Vec<&str> = Vec::with_capacity(MAX_PREVIEW_LINES);
    for (idx, line) in raw_str.lines().enumerate() {
        if idx >= MAX_PREVIEW_LINES {
            truncated = true;
            break;
        }
        let (sliced_line, line_cut) = truncate_utf8_cluster_safe(line, MAX_PREVIEW_LINE_BYTES);
        if line_cut {
            truncated = true;
        }
        lines.push(sliced_line);
    }
    let snippet = lines.join("\n");
    let language = detect_language(path).to_string();
    let line_count = lines.len();
    let size_label = format_byte_size(effective_total);

    if language == "markdown" {
        return FilePreview {
            path: display_path,
            name,
            kind: "markdown".to_string(),
            language,
            summary: format!("Markdown · {size_label} · {line_count} lines"),
            markdown: snippet,
            entries: Vec::new(),
            truncated,
            ..Default::default()
        };
    }

    let fence = safe_code_fence(&snippet);
    let lang_tag = if language == "text" {
        ""
    } else {
        language.as_str()
    };
    let markdown = format!("{fence}{lang_tag}\n{snippet}\n{fence}");
    let lang_display = language.to_ascii_uppercase();
    let summary = format!("{lang_display} · {size_label} · {line_count} lines");

    FilePreview {
        path: display_path,
        name,
        kind: "code".to_string(),
        language,
        summary,
        markdown,
        entries: Vec::new(),
        truncated,
        ..Default::default()
    }
}

fn error_preview(display_path: String, name: String, summary: String) -> FilePreview {
    FilePreview {
        path: display_path,
        name,
        kind: "error".to_string(),
        summary,
        ..Default::default()
    }
}

/// Strips a trailing incomplete UTF-8 multi-byte sequence when `bytes` was cut at a byte budget,
/// avoiding spurious `U+FFFD` replacement characters on valid CJK or emoji boundaries.
pub(crate) fn slice_utf8_boundary_bytes(bytes: &[u8], truncated: bool) -> &[u8] {
    if !truncated || bytes.is_empty() {
        return bytes;
    }
    match std::str::from_utf8(bytes) {
        Ok(_) => bytes,
        Err(err) if err.error_len().is_none() => &bytes[..err.valid_up_to()],
        Err(_) => {
            let mut tail_start = bytes.len();
            let min_scan = bytes.len().saturating_sub(3);
            while tail_start > min_scan && (bytes[tail_start - 1] & 0b1100_0000) == 0b1000_0000 {
                tail_start -= 1;
            }
            if tail_start > 0 {
                let lead = bytes[tail_start - 1];
                let expected = if lead >= 0xF0 {
                    4
                } else if lead >= 0xE0 {
                    3
                } else if lead >= 0xC2 {
                    2
                } else {
                    1
                };
                let have = bytes.len() - (tail_start - 1);
                if expected > 1 && have < expected {
                    return &bytes[..tail_start - 1];
                }
            }
            bytes
        }
    }
}

pub(crate) fn decode_preview_utf8(bytes: &[u8], truncated: bool) -> Cow<'_, str> {
    let aligned = slice_utf8_boundary_bytes(bytes, truncated);
    match std::str::from_utf8(aligned) {
        Ok(valid) => Cow::Borrowed(valid),
        Err(_) => String::from_utf8_lossy(aligned),
    }
}

/// Truncates `text` to at most `max_bytes` without splitting a UTF-8 scalar or leaving a broken
/// emoji ZWJ / skin-tone / variation-selector / regional-indicator-flag cluster at the boundary.
pub(crate) fn truncate_utf8_cluster_safe(text: &str, max_bytes: usize) -> (&str, bool) {
    if text.len() <= max_bytes {
        return (text, false);
    }
    let mut end = max_bytes;
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    // If the next scalar attaches to the preceding cluster (ZWJ, variation selector, skin-tone,
    // combining mark), step back across the incomplete cluster unless it spans the entire prefix.
    while end > 0 {
        let next_ch = text[end..].chars().next();
        if next_ch.is_some_and(is_cluster_continuation)
            && let Some((prev_idx, _)) = text[..end].char_indices().next_back()
        {
            if prev_idx == 0 {
                break;
            }
            end = prev_idx;
            continue;
        }
        break;
    }
    let trimmed = trim_dangling_cluster_tail(&text[..end]);
    (trimmed, true)
}

fn trim_dangling_cluster_tail(mut prefix: &str) -> &str {
    while let Some((idx, ch)) = prefix.char_indices().next_back() {
        if ch == '\u{200D}' && idx > 0 {
            prefix = &prefix[..idx];
            if let Some((base_idx, _)) = prefix.char_indices().next_back()
                && base_idx > 0
            {
                prefix = &prefix[..base_idx];
                continue;
            }
        }
        break;
    }
    // Avoid leaving an odd trailing Regional Indicator half-flag (`U+1F1E6..=U+1F1FF`).
    let flag_run = prefix
        .chars()
        .rev()
        .take_while(|c| ('\u{1F1E6}'..='\u{1F1FF}').contains(c))
        .count();
    if flag_run % 2 == 1
        && let Some((idx, _)) = prefix.char_indices().next_back()
        && idx > 0
    {
        prefix = &prefix[..idx];
    }
    prefix
}

const fn is_cluster_continuation(ch: char) -> bool {
    matches!(
        ch,
        '\u{200D}'
            | '\u{FE0E}'
            | '\u{FE0F}'
            | '\u{20E3}'
            | '\u{1F3FB}'..='\u{1F3FF}'
            | '\u{0300}'..='\u{036F}'
            | '\u{1AB0}'..='\u{1AFF}'
            | '\u{1DC0}'..='\u{1DFF}'
            | '\u{20D0}'..='\u{20FF}'
            | '\u{FE20}'..='\u{FE2F}'
    )
}

pub(super) fn safe_code_fence(text: &str) -> String {
    let mut max_run = 2usize;
    let mut current = 0usize;
    for ch in text.chars() {
        if ch == '`' {
            current += 1;
            if current > max_run {
                max_run = current;
            }
        } else {
            current = 0;
        }
    }
    "`".repeat(max_run + 1)
}

pub(crate) fn format_byte_size(bytes: u64) -> String {
    const KB: u64 = 1024;
    const MB: u64 = 1024 * 1024;
    const GB: u64 = 1024 * 1024 * 1024;
    if bytes >= GB {
        format!("{:.1} GB", bytes as f64 / GB as f64)
    } else if bytes >= MB {
        format!("{:.1} MB", bytes as f64 / MB as f64)
    } else if bytes >= KB {
        format!("{:.1} KB", bytes as f64 / KB as f64)
    } else {
        format!("{bytes} B")
    }
}
