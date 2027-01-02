//! Markdown frontmatter stripper, interactive `- [ ]` / `- [x]` checklist parser,
//! and in-place task toggle helpers for Quick Notes preview & scratchpad drawer.

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NotePreviewBlock {
    pub key: String,
    pub is_task: bool,
    pub checked: bool,
    pub indent_level: usize,
    pub line_index: usize,
    pub text: String,
    pub markdown: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NoteStats {
    pub done_tasks: usize,
    pub total_tasks: usize,
    pub word_count: usize,
    pub char_count: usize,
    pub snippet: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoteTagStat {
    pub tag: String,
    pub count: usize,
}

/// Strips optional leading `---\n...\n---` frontmatter while preserving exact
/// 0-based line indices into `body` so interactive checkbox clicks mutate the right line.
fn content_start_line(lines: &[&str]) -> usize {
    if lines.first().copied() != Some("---") {
        return 0;
    }
    for (idx, &line) in lines.iter().enumerate().skip(1) {
        if line.trim() == "---" {
            return idx + 1;
        }
    }
    0
}

fn parse_task_line(line: &str) -> Option<(usize, bool, &str)> {
    let leading_spaces = line.bytes().take_while(|&b| b == b' ').count();
    let indent_level = (leading_spaces / 2).min(3);
    let trimmed = line.trim_start();
    let rest = trimmed
        .strip_prefix("- ")
        .or_else(|| trimmed.strip_prefix("* "))?;
    if let Some(after) = rest.strip_prefix("[ ] ") {
        Some((indent_level, false, after.trim()))
    } else if let Some(after) = rest
        .strip_prefix("[x] ")
        .or_else(|| rest.strip_prefix("[X] "))
    {
        Some((indent_level, true, after.trim()))
    } else if rest == "[ ]" {
        Some((indent_level, false, ""))
    } else if rest == "[x]" || rest == "[X]" {
        Some((indent_level, true, ""))
    } else {
        None
    }
}

pub fn parse_note_markdown(body: &str) -> (Vec<NotePreviewBlock>, NoteStats) {
    let lines: Vec<&str> = body.lines().collect();
    let start = content_start_line(&lines);
    let mut blocks = Vec::new();
    let mut md_buf = String::new();
    let mut md_start_line = start;
    let mut stats = NoteStats::default();

    let flush_md = |buf: &mut String, start_ln: usize, out: &mut Vec<NotePreviewBlock>| {
        let trimmed = buf.trim();
        if !trimmed.is_empty() {
            out.push(NotePreviewBlock {
                key: format!("md-{start_ln}"),
                is_task: false,
                checked: false,
                indent_level: 0,
                line_index: start_ln,
                text: String::new(),
                markdown: trimmed.to_string(),
            });
        }
        buf.clear();
    };

    for (line_idx, &line) in lines.iter().enumerate().skip(start) {
        let clean_for_stats = line.trim();
        if !clean_for_stats.is_empty() {
            stats.word_count += clean_for_stats.split_whitespace().count();
            stats.char_count += clean_for_stats.chars().count();
            if stats.snippet.is_empty() && !clean_for_stats.starts_with('#') {
                let text_only = if let Some((_, _, task_txt)) = parse_task_line(line) {
                    task_txt
                } else {
                    clean_for_stats.trim_start_matches("- ")
                };
                stats.snippet = text_only.chars().take(68).collect();
            }
        }

        if let Some((indent_level, checked, task_text)) = parse_task_line(line) {
            flush_md(&mut md_buf, md_start_line, &mut blocks);
            stats.total_tasks += 1;
            if checked {
                stats.done_tasks += 1;
            }
            blocks.push(NotePreviewBlock {
                key: format!("task-{line_idx}"),
                is_task: true,
                checked,
                indent_level,
                line_index: line_idx,
                text: task_text.replace('`', ""),
                markdown: String::new(),
            });
            md_start_line = line_idx + 1;
        } else {
            if md_buf.is_empty() {
                md_start_line = line_idx;
            } else {
                md_buf.push('\n');
            }
            md_buf.push_str(line);
        }
    }
    flush_md(&mut md_buf, md_start_line, &mut blocks);
    (blocks, stats)
}

pub fn toggle_checkbox_line(body: &str, line_index: usize) -> Option<(String, bool)> {
    let mut lines: Vec<String> = body.lines().map(ToString::to_string).collect();
    let line = lines.get_mut(line_index)?;
    let (new_line, next_checked) = if let Some(pos) = line.find("[ ]") {
        let mut updated = String::with_capacity(line.len());
        updated.push_str(&line[..pos]);
        updated.push_str("[x]");
        updated.push_str(&line[pos + 3..]);
        (updated, true)
    } else {
        let pos = line.find("[x]").or_else(|| line.find("[X]"))?;
        let mut updated = String::with_capacity(line.len());
        updated.push_str(&line[..pos]);
        updated.push_str("[ ]");
        updated.push_str(&line[pos + 3..]);
        (updated, false)
    };
    *line = new_line;
    Some((lines.join("\n"), next_checked))
}

pub fn append_checklist_item(body: &str, item_text: &str) -> String {
    let clean = item_text.trim();
    if clean.is_empty() {
        return body.to_string();
    }
    let formatted =
        if clean.starts_with("- [ ]") || clean.starts_with("- [x]") || clean.starts_with("* [ ]") {
            clean.to_string()
        } else {
            format!("- [ ] {clean}")
        };
    let mut out = body.trim_end().to_string();
    out.push('\n');
    out.push_str(&formatted);
    out
}
