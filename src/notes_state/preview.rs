use std::collections::BTreeMap;

use spark_core::notes::NoteSummary;

use super::super::{PreviewBlockDisplay, TagPillDisplay};
use crate::runtime_bridge::format_date_ymd_utc;

/// Splits Markdown into contiguous GFM `<GpuiMarkdown>` chunks and interactive clickable
/// `- [ ]` / `- [x]` task items while keeping fenced code blocks intact.
pub(crate) fn parse_preview_blocks(markdown: &str) -> Vec<PreviewBlockDisplay> {
    if markdown.trim().is_empty() {
        return Vec::new();
    }
    let mut blocks = Vec::new();
    let mut md_chunk = String::new();
    let mut md_start_line = 0_usize;
    let mut fence: Option<char> = None;

    for (line_idx, raw_line) in markdown.lines().enumerate() {
        let line = raw_line.trim_end_matches('\r');
        let is_fence = update_fence(line, &mut fence);
        if !is_fence
            && fence.is_none()
            && let Some(task) = parse_task_line(line)
        {
            flush_markdown_chunk(&mut blocks, &mut md_chunk, md_start_line);
            blocks.push(PreviewBlockDisplay {
                key: format!("task-{line_idx}"),
                is_task: true,
                line_index: line_idx,
                checked: task.checked,
                indent_level: task.indent_level,
                text: task.text,
                markdown: String::new(),
            });
            md_start_line = line_idx + 1;
            continue;
        }
        if md_chunk.is_empty() {
            md_start_line = line_idx;
        } else {
            md_chunk.push('\n');
        }
        md_chunk.push_str(line);
    }
    flush_markdown_chunk(&mut blocks, &mut md_chunk, md_start_line);
    blocks
}

struct ParsedTaskLine {
    checked: bool,
    indent_level: usize,
    text: String,
}

fn parse_task_line(line: &str) -> Option<ParsedTaskLine> {
    let bytes = line.as_bytes();
    let mut idx = 0;
    let mut spaces = 0_usize;
    while idx < bytes.len() && matches!(bytes[idx], b' ' | b'\t' | b'>') {
        spaces += if bytes[idx] == b'\t' { 2 } else { 1 };
        idx += 1;
    }
    if idx >= bytes.len() || !matches!(bytes[idx], b'-' | b'*' | b'+') {
        return None;
    }
    idx += 1;
    let after_bullet = idx;
    while idx < bytes.len() && matches!(bytes[idx], b' ' | b'\t') {
        idx += 1;
    }
    if idx == after_bullet || idx + 3 > bytes.len() || bytes[idx] != b'[' || bytes[idx + 2] != b']'
    {
        return None;
    }
    let checked = match bytes[idx + 1] {
        b' ' => false,
        b'x' | b'X' => true,
        _ => return None,
    };
    let after_bracket = idx + 3;
    if after_bracket < bytes.len() && !matches!(bytes[after_bracket], b' ' | b'\t') {
        return None;
    }
    let text = line[after_bracket..].trim().to_string();
    Some(ParsedTaskLine {
        checked,
        indent_level: (spaces / 2).min(3),
        text,
    })
}

fn flush_markdown_chunk(
    blocks: &mut Vec<PreviewBlockDisplay>,
    chunk: &mut String,
    start_line: usize,
) {
    let trimmed = chunk.trim();
    if !trimmed.is_empty() {
        blocks.push(PreviewBlockDisplay {
            key: format!("md-{start_line}"),
            is_task: false,
            line_index: start_line,
            checked: false,
            indent_level: 0,
            text: String::new(),
            markdown: chunk.clone(),
        });
    }
    chunk.clear();
}

fn update_fence(line: &str, fence: &mut Option<char>) -> bool {
    let trimmed = line.trim_start();
    for marker in ['`', '~'] {
        if trimmed.starts_with(marker) {
            let count = trimmed.chars().take_while(|&ch| ch == marker).count();
            if count >= 3 {
                match *fence {
                    None => *fence = Some(marker),
                    Some(active) if active == marker => *fence = None,
                    Some(_) => {}
                }
                return true;
            }
        }
    }
    false
}

/// Aggregates `#tag` counts across all notes, ordered by frequency descending then name ascending.
pub(crate) fn collect_tag_pills(
    all_notes: &[NoteSummary],
    active_tag: &str,
) -> Vec<TagPillDisplay> {
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for note in all_notes {
        for tag in &note.tags {
            let normalized = tag.to_ascii_lowercase();
            *counts.entry(normalized).or_insert(0) += 1;
        }
    }
    let mut pills: Vec<TagPillDisplay> = counts
        .into_iter()
        .map(|(tag, count)| {
            let active = !active_tag.is_empty() && tag.eq_ignore_ascii_case(active_tag);
            let label = format!("#{tag}");
            TagPillDisplay {
                tag,
                label,
                count,
                active,
            }
        })
        .collect();
    pills.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.tag.cmp(&b.tag)));
    pills
}

/// Formats `modified_ms` relative to `now_ms` with bilingual `en` / `zh-CN` labels.
pub(crate) fn format_relative_time(modified_ms: i64, now_ms: i64, locale: &str) -> String {
    let zh = locale.eq_ignore_ascii_case("zh-CN");
    if modified_ms <= 0 {
        return if zh { "刚刚" } else { "Just now" }.to_string();
    }
    let delta_secs = now_ms.saturating_sub(modified_ms).max(0) / 1_000;
    if delta_secs < 60 {
        return if zh { "刚刚" } else { "Just now" }.to_string();
    }
    let mins = delta_secs / 60;
    if mins < 60 {
        return if zh {
            format!("{mins} 分钟前")
        } else {
            format!("{mins}m")
        };
    }
    let hours = mins / 60;
    if hours < 24 {
        return if zh {
            format!("{hours} 小时前")
        } else {
            format!("{hours}h")
        };
    }
    let days = hours / 24;
    if days == 1 {
        return if zh { "昨天" } else { "Yesterday" }.to_string();
    }
    if days < 7 {
        return if zh {
            format!("{days} 天前")
        } else {
            format!("{days}d")
        };
    }
    format_date_ymd_utc(modified_ms)
}
