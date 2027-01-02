//! Focused file-context preview with regex- and word-aware matched-span highlighting for Live Grep rows.

use std::io::Read;
use std::path::Path;
use std::sync::atomic::Ordering;

#[path = "grep_match.rs"]
mod grep_match;

pub use grep_match::GrepMatchOptions;
#[cfg(test)]
pub(in crate::runtime_bridge) use grep_match::{MATCH_LEFT_CONTEXT, MAX_LINE_CHARS};

use super::launcher::install;
use super::runtime::PREVIEW_GEN;
use super::triggers::lock_mutex;
use super::types::{PreviewFuture, PreviewGrepLineSnapshot, PreviewSnapshot};

const MAX_GREP_PREVIEW_BYTES: u64 = 2 * 1024 * 1024;
pub(super) const CONTEXT_BEFORE: usize = 10;
pub(super) const CONTEXT_AFTER: usize = 18;

/// Parses a `live-grep:<abs_path>:<line>:<col>` item ID from the right so Windows
/// drive letters (`C:\...`) and paths containing colons still parse cleanly.
pub fn parse_grep_item_id(id: &str) -> Option<(String, u32, u32)> {
    let rest = id.strip_prefix("live-grep:")?;
    let (before_col, col_str) = rest.rsplit_once(':')?;
    let (path, line_str) = before_col.rsplit_once(':')?;
    let line = line_str.parse::<u32>().ok()?;
    let col = col_str.parse::<u32>().ok()?;
    if path.is_empty() || line == 0 {
        return None;
    }
    Some((path.to_string(), line, col))
}

/// Asynchronously loads a syntax-aware context window centered on `line` with all
/// regex/word-matched spans highlighted, sharing cancellation with [`super::load_preview_async`].
pub fn load_grep_preview_async(
    path: String,
    line: u32,
    col: u32,
    needle: String,
    options: GrepMatchOptions,
) -> PreviewFuture {
    let trimmed = path.trim().to_string();
    if trimmed.is_empty() || line == 0 {
        return super::preview::stale_preview();
    }
    let runtime = install();
    let generation = PREVIEW_GEN.fetch_add(1, Ordering::AcqRel) + 1;
    let cancel = runtime.scope.token().child_token();
    {
        let mut active = lock_mutex(&runtime.preview_cancel);
        if let Some(prev) = active.replace(cancel.clone()) {
            prev.cancel();
        }
    }
    Box::pin(async move {
        let cancel_task = cancel.clone();
        let joined = runtime.tokio.spawn(async move {
            let result = tokio::task::spawn_blocking(move || {
                if cancel_task.is_cancelled() {
                    return None;
                }
                build_grep_preview_with_options(Path::new(&trimmed), line, col, &needle, options)
            })
            .await
            .ok()
            .flatten();
            if cancel.is_cancelled() || PREVIEW_GEN.load(Ordering::Acquire) != generation {
                return PreviewSnapshot::stale();
            }
            result.unwrap_or_else(PreviewSnapshot::stale)
        });
        joined.await.unwrap_or_else(|_| PreviewSnapshot::stale())
    })
}

#[cfg(test)]
pub(super) fn build_grep_preview(
    path: &Path,
    line: u32,
    col: u32,
    needle: &str,
    case_sensitive: bool,
) -> Option<PreviewSnapshot> {
    build_grep_preview_with_options(
        path,
        line,
        col,
        needle,
        GrepMatchOptions::new(case_sensitive, false, true),
    )
}

pub(super) fn build_grep_preview_with_options(
    path: &Path,
    line: u32,
    col: u32,
    needle: &str,
    options: GrepMatchOptions,
) -> Option<PreviewSnapshot> {
    let file = std::fs::File::open(path).ok()?;
    let mut raw = Vec::new();
    file.take(MAX_GREP_PREVIEW_BYTES + 1)
        .read_to_end(&mut raw)
        .ok()?;
    let truncated = raw.len() as u64 > MAX_GREP_PREVIEW_BYTES;
    if truncated {
        raw.truncate(MAX_GREP_PREVIEW_BYTES as usize);
    }
    let content = String::from_utf8_lossy(&raw);
    let lines: Vec<&str> = content.lines().collect();
    let total = lines.len();
    let grep_lines = build_grep_lines_with_options(&lines, line, col, needle, options);
    let file_name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| path.display().to_string());
    let language = language_for_path(path);
    let summary = format!("Line {line} · {total} lines");
    Some(PreviewSnapshot {
        stale: false,
        path: path.display().to_string(),
        name: format!("{file_name}:{line}"),
        kind: "grep".to_string(),
        language,
        summary,
        markdown: String::new(),
        entries: Vec::new(),
        grep_lines,
        truncated,
        image_path: String::new(),
        width: 0,
        height: 0,
        page: 0,
        page_count: 0,
        duration_ms: 0,
    })
}

#[cfg(test)]
pub(crate) fn build_grep_lines(
    lines: &[&str],
    target_line: u32,
    target_col: u32,
    needle: &str,
    case_sensitive: bool,
) -> Vec<PreviewGrepLineSnapshot> {
    build_grep_lines_with_options(
        lines,
        target_line,
        target_col,
        needle,
        GrepMatchOptions::new(case_sensitive, false, true),
    )
}

pub(crate) fn build_grep_lines_with_options(
    lines: &[&str],
    target_line: u32,
    target_col: u32,
    needle: &str,
    options: GrepMatchOptions,
) -> Vec<PreviewGrepLineSnapshot> {
    if lines.is_empty() {
        return Vec::new();
    }
    let idx = (target_line as usize)
        .saturating_sub(1)
        .min(lines.len() - 1);
    let start = idx.saturating_sub(CONTEXT_BEFORE);
    let end = (idx + CONTEXT_AFTER + 1).min(lines.len());
    let slice = &lines[start..end];
    let dedent = common_indent(slice);
    let matcher = grep_match::compile_grep_matcher(needle, options);
    slice
        .iter()
        .enumerate()
        .map(|(offset, raw)| {
            let line_idx = start + offset;
            let is_match = line_idx == idx;
            let trimmed = raw.trim_end_matches(['\r', '\n']);
            let expanded = trimmed.replace('\t', "    ");
            let dedented = strip_leading_spaces(&expanded, dedent);
            let adjusted_col = if is_match {
                Some(
                    (target_col as usize)
                        .saturating_sub(1)
                        .saturating_sub(dedent),
                )
            } else {
                None
            };
            let highlighted =
                grep_match::highlight_grep_line(&dedented, &matcher, adjusted_col, is_match);
            PreviewGrepLineSnapshot {
                line_no: (line_idx + 1).to_string(),
                before: highlighted.before,
                matched: highlighted.matched,
                after: highlighted.after,
                segments: highlighted.segments,
                is_match,
            }
        })
        .collect()
}

fn common_indent(lines: &[&str]) -> usize {
    lines
        .iter()
        .filter_map(|line| {
            let expanded = line.trim_end_matches(['\r', '\n']).replace('\t', "    ");
            if expanded.trim().is_empty() {
                None
            } else {
                Some(expanded.bytes().take_while(|b| *b == b' ').count())
            }
        })
        .min()
        .unwrap_or(0)
}

fn strip_leading_spaces(text: &str, count: usize) -> String {
    let drop = text
        .bytes()
        .take(count)
        .take_while(|byte| *byte == b' ')
        .count();
    text[drop..].to_string()
}

fn language_for_path(path: &Path) -> String {
    let ext = path
        .extension()
        .and_then(|value| value.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    match ext.as_str() {
        "rs" => "rust",
        "ts" | "tsx" => "typescript",
        "js" | "jsx" | "mjs" => "javascript",
        "py" => "python",
        "toml" => "toml",
        "json" | "jsonc" => "json",
        "yml" | "yaml" => "yaml",
        "md" => "markdown",
        "sh" | "bash" | "zsh" => "shell",
        "go" => "go",
        "c" | "h" => "c",
        "cc" | "cpp" | "hpp" => "cpp",
        _ => "",
    }
    .to_string()
}
