use std::io::Read;

use std::path::Path;

use super::detect_language;
use crate::model::{FilePreview, PreviewDirEntry};

const MAX_PREVIEW_BYTES: usize = 32 * 1024;
const MAX_PREVIEW_LINES: usize = 180;
const MAX_PREVIEW_DIR_ENTRIES: usize = 60;

pub(super) fn preview_directory(path: &Path, display_path: String, name: String) -> FilePreview {
    let read_dir = match std::fs::read_dir(path) {
        Ok(iter) => iter,
        Err(err) => {
            return FilePreview {
                path: display_path,
                name,
                kind: "error".to_string(),
                language: String::new(),
                summary: format!("Cannot list directory: {err}"),
                markdown: String::new(),
                entries: Vec::new(),
                truncated: false,
                ..Default::default()
            };
        }
    };

    let mut all_entries: Vec<PreviewDirEntry> = Vec::new();
    for entry in read_dir.flatten() {
        let child_name = entry.file_name().to_string_lossy().into_owned();
        if child_name.starts_with('.') {
            continue;
        }
        let child_path = entry.path();
        let meta_info = std::fs::metadata(&child_path).ok();
        let is_dir = meta_info.as_ref().is_some_and(std::fs::Metadata::is_dir);
        let meta = if is_dir {
            "Folder".to_string()
        } else if let Some(m) = meta_info {
            format_byte_size(m.len())
        } else {
            String::new()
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
    let truncated = total > MAX_PREVIEW_DIR_ENTRIES;
    all_entries.truncate(MAX_PREVIEW_DIR_ENTRIES);

    let dir_count = all_entries.iter().filter(|e| e.is_dir).count();
    let file_count = all_entries.len().saturating_sub(dir_count);
    let summary = if total == 0 {
        "Empty folder".to_string()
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
    let mut file = match std::fs::File::open(path) {
        Ok(file) => file,
        Err(err) => {
            return FilePreview {
                path: display_path,
                name,
                kind: "error".to_string(),
                language: String::new(),
                summary: format!("Cannot open file: {err}"),
                markdown: String::new(),
                entries: Vec::new(),
                truncated: false,
                ..Default::default()
            };
        }
    };

    let mut buffer = Vec::with_capacity(MAX_PREVIEW_BYTES.min(total_bytes as usize) + 1);
    let mut reader = (&mut file).take((MAX_PREVIEW_BYTES + 1) as u64);
    if let Err(err) = reader.read_to_end(&mut buffer) {
        return FilePreview {
            path: display_path,
            name,
            kind: "error".to_string(),
            language: String::new(),
            summary: format!("Failed to read file: {err}"),
            markdown: String::new(),
            entries: Vec::new(),
            truncated: false,
            ..Default::default()
        };
    }

    let mut truncated = buffer.len() > MAX_PREVIEW_BYTES || total_bytes > MAX_PREVIEW_BYTES as u64;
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
            summary: format!("Binary file · {} · {ext}", format_byte_size(total_bytes)),
            markdown: String::new(),
            entries: Vec::new(),
            truncated: false,
            ..Default::default()
        };
    }

    let raw_text = String::from_utf8_lossy(&buffer);
    let mut lines: Vec<&str> = Vec::with_capacity(MAX_PREVIEW_LINES);
    for (idx, line) in raw_text.lines().enumerate() {
        if idx >= MAX_PREVIEW_LINES {
            truncated = true;
            break;
        }
        lines.push(line);
    }
    let snippet = lines.join("\n");
    let language = detect_language(path).to_string();
    let line_count = lines.len();
    let size_label = format_byte_size(total_bytes);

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
