use super::model::NoteStats;

const WORDS_PER_MINUTE: usize = 200;
const MAX_PREVIEW_CHARS: usize = 160;

#[derive(Clone, Copy, PartialEq, Eq)]
enum CheckboxState {
    Open,
    Completed,
}

struct ParsedCheckbox {
    state: CheckboxState,
    state_byte_idx: usize,
    after_marker_byte_idx: usize,
}

/// Toggles `- [ ]` ↔ `- [x]` and `* [ ]` ↔ `* [x]` (plus `+ [ ]` and `[X]`) on `line_idx`
/// (0-indexed), preserving exact indentation, bullet character, and `\n` / `\r\n` endings.
pub fn toggle_checkbox_at_line(content: &str, line_idx: usize) -> String {
    let mut out = String::with_capacity(content.len());
    let mut current_idx = 0;
    let mut offset = 0;
    let bytes = content.as_bytes();
    while offset < bytes.len() {
        let line_start = offset;
        while offset < bytes.len() && bytes[offset] != b'\n' {
            offset += 1;
        }
        let has_lf = offset < bytes.len() && bytes[offset] == b'\n';
        let has_crlf = has_lf && offset > line_start && bytes[offset - 1] == b'\r';
        let line_end = if has_crlf { offset - 1 } else { offset };
        if has_lf {
            offset += 1;
        }
        let line = &content[line_start..line_end];
        if current_idx == line_idx
            && let Some(parsed) = parse_checkbox_line(line)
        {
            out.push_str(&line[..parsed.state_byte_idx]);
            out.push(match parsed.state {
                CheckboxState::Open => 'x',
                CheckboxState::Completed => ' ',
            });
            out.push_str(&line[parsed.state_byte_idx + 1..]);
        } else {
            out.push_str(line);
        }
        if has_crlf {
            out.push_str("\r\n");
        } else if has_lf {
            out.push('\n');
        }
        current_idx += 1;
    }
    out
}

/// Extracts normalized `#tag`, `#nested/tag`, and CJK `#待办` names (without leading `#`),
/// ignoring Markdown headings, fenced/inline code, URLs/paths, pure numbers, and hex colors.
pub fn extract_tags(content: &str) -> Vec<String> {
    let mut tags = Vec::new();
    let mut fence: Option<char> = None;
    for raw_line in content.lines() {
        let line = raw_line.trim_end_matches('\r');
        if update_fence_state(line, &mut fence) || fence.is_some() {
            continue;
        }
        collect_tags_from_line(line, &mut tags);
    }
    tags
}

/// Computes CJK + Latin word count, character count, reading time, and checklist progress.
pub fn compute_stats(content: &str) -> NoteStats {
    if content.is_empty() {
        return NoteStats::default();
    }
    let char_count = content.chars().filter(|&ch| ch != '\r').count();
    let mut line_count = 0_usize;
    let mut word_count = 0_usize;
    let mut open_tasks = 0_usize;
    let mut completed_tasks = 0_usize;
    let mut fence: Option<char> = None;

    for raw_line in content.lines() {
        line_count += 1;
        let line = raw_line.trim_end_matches('\r');
        let is_fence_delimiter = update_fence_state(line, &mut fence);
        if is_fence_delimiter {
            continue;
        }
        let text_for_words = if fence.is_none()
            && let Some(checkbox) = parse_checkbox_line(line)
        {
            match checkbox.state {
                CheckboxState::Open => open_tasks += 1,
                CheckboxState::Completed => completed_tasks += 1,
            }
            &line[checkbox.after_marker_byte_idx..]
        } else {
            line
        };
        word_count += count_line_words(text_for_words);
    }

    let reading_time_secs = if word_count == 0 {
        0
    } else {
        ((word_count as u64) * 60).div_ceil(WORDS_PER_MINUTE as u64)
    };
    let reading_time_mins = if word_count == 0 {
        0
    } else {
        (word_count.div_ceil(WORDS_PER_MINUTE) as u32).max(1)
    };

    NoteStats {
        word_count,
        char_count,
        line_count,
        reading_time_mins,
        reading_time_secs,
        open_tasks,
        completed_tasks,
    }
}

/// Derives a display title and collapsed single-line preview from Markdown content.
pub fn extract_title_and_preview(id: &str, content: &str) -> (String, String) {
    let fallback_title = id.strip_suffix(".md").unwrap_or(id);
    let mut title: Option<String> = None;
    let mut preview_words = Vec::new();
    let mut preview_chars = 0_usize;
    let mut fence: Option<char> = None;

    for raw_line in content.lines() {
        let line = raw_line.trim_end_matches('\r');
        if update_fence_state(line, &mut fence) || fence.is_some() {
            continue;
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if title.is_none() {
            let cleaned = strip_markdown_lead(trimmed);
            if !cleaned.is_empty() {
                title = Some(cleaned);
                continue;
            }
        }
        if preview_chars < MAX_PREVIEW_CHARS {
            let cleaned = strip_markdown_lead(trimmed);
            for token in cleaned.split_whitespace() {
                if preview_chars >= MAX_PREVIEW_CHARS {
                    break;
                }
                preview_chars += token.chars().count() + 1;
                preview_words.push(token.to_string());
            }
        }
    }

    let final_title = title.unwrap_or_else(|| fallback_title.to_string());
    let mut preview = preview_words.join(" ");
    if preview.chars().count() > MAX_PREVIEW_CHARS {
        preview = preview.chars().take(MAX_PREVIEW_CHARS).collect();
        preview.push('…');
    }
    (final_title, preview)
}

fn strip_markdown_lead(trimmed: &str) -> String {
    if let Some(checkbox) = parse_checkbox_line(trimmed) {
        return trimmed[checkbox.after_marker_byte_idx..].trim().to_string();
    }
    let without_hashes = trimmed.trim_start_matches('#');
    if without_hashes.len() < trimmed.len()
        && (without_hashes.is_empty() || without_hashes.starts_with(char::is_whitespace))
    {
        return without_hashes.trim().to_string();
    }
    for prefix in ["- ", "* ", "+ ", "> "] {
        if let Some(rest) = trimmed.strip_prefix(prefix) {
            return rest.trim().to_string();
        }
    }
    trimmed.to_string()
}

fn parse_checkbox_line(line: &str) -> Option<ParsedCheckbox> {
    let bytes = line.as_bytes();
    let mut idx = 0;
    while idx < bytes.len() && matches!(bytes[idx], b' ' | b'\t' | b'>') {
        idx += 1;
    }
    if idx >= bytes.len() || !matches!(bytes[idx], b'-' | b'*' | b'+') {
        return None;
    }
    idx += 1;
    let bullet_after = idx;
    while idx < bytes.len() && matches!(bytes[idx], b' ' | b'\t') {
        idx += 1;
    }
    if idx == bullet_after || idx + 3 > bytes.len() || bytes[idx] != b'[' || bytes[idx + 2] != b']'
    {
        return None;
    }
    let state = match bytes[idx + 1] {
        b' ' => CheckboxState::Open,
        b'x' | b'X' => CheckboxState::Completed,
        _ => return None,
    };
    let after_bracket = idx + 3;
    if after_bracket < bytes.len() && !matches!(bytes[after_bracket], b' ' | b'\t') {
        return None;
    }
    let state_byte_idx = idx + 1;
    let mut text_start = after_bracket;
    while text_start < bytes.len() && matches!(bytes[text_start], b' ' | b'\t') {
        text_start += 1;
    }
    Some(ParsedCheckbox {
        state,
        state_byte_idx,
        after_marker_byte_idx: text_start,
    })
}

fn update_fence_state(line: &str, fence: &mut Option<char>) -> bool {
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

fn collect_tags_from_line(line: &str, out: &mut Vec<String>) {
    let chars: Vec<(usize, char)> = line.char_indices().collect();
    let mut pos = 0;
    let mut in_inline_code = false;
    while pos < chars.len() {
        let (_, ch) = chars[pos];
        if ch == '`' {
            in_inline_code = !in_inline_code;
            pos += 1;
            continue;
        }
        if in_inline_code || ch != '#' {
            pos += 1;
            continue;
        }
        let prev = pos.checked_sub(1).map(|idx| chars[idx].1);
        if !is_valid_tag_boundary_before(prev) {
            pos += 1;
            continue;
        }
        if pos + 1 >= chars.len() || chars[pos + 1].1 == '#' {
            while pos < chars.len() && chars[pos].1 == '#' {
                pos += 1;
            }
            continue;
        }
        let start_byte = chars[pos + 1].0;
        let mut end_pos = pos + 1;
        while end_pos < chars.len() && is_tag_char(chars[end_pos].1) {
            end_pos += 1;
        }
        let end_byte = if end_pos < chars.len() {
            chars[end_pos].0
        } else {
            line.len()
        };
        let candidate = line[start_byte..end_byte].trim_end_matches(['/', '-', '_']);
        if is_valid_tag_token(candidate) {
            let normalized: String = candidate.chars().map(|c| c.to_ascii_lowercase()).collect();
            if !out.iter().any(|existing: &String| {
                existing.eq_ignore_ascii_case(&normalized) && existing == &normalized
            }) {
                out.push(normalized);
            }
        }
        pos = end_pos;
    }
}

fn is_valid_tag_boundary_before(prev: Option<char>) -> bool {
    match prev {
        None => true,
        Some(ch) => {
            ch.is_whitespace()
                || matches!(
                    ch,
                    '(' | '[' | '{' | '"' | '\'' | '，' | '。' | '：' | '；' | '（' | '【' | '、'
                )
        }
    }
}

fn is_tag_char(ch: char) -> bool {
    ch.is_alphanumeric() || matches!(ch, '_' | '-' | '/')
}

fn is_valid_tag_token(candidate: &str) -> bool {
    if candidate.is_empty()
        || candidate.len() > 80
        || candidate.starts_with(['/', '-'])
        || candidate.contains("//")
    {
        return false;
    }
    if !candidate
        .chars()
        .any(|ch| ch.is_alphabetic() || is_cjk_char(ch))
    {
        return false;
    }
    if !candidate.contains('/') && is_hex_color_literal(candidate) {
        return false;
    }
    true
}

fn is_hex_color_literal(token: &str) -> bool {
    if !token.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return false;
    }
    match token.len() {
        3 | 6 | 8 => true,
        4 => token.bytes().any(|byte| byte.is_ascii_digit()),
        _ => false,
    }
}

fn count_line_words(line: &str) -> usize {
    let mut words = 0_usize;
    let mut in_latin_word = false;
    let mut chars = line.chars().peekable();
    while let Some(ch) = chars.next() {
        if is_cjk_char(ch) {
            if in_latin_word {
                words += 1;
                in_latin_word = false;
            }
            words += 1;
        } else if ch.is_alphanumeric() {
            in_latin_word = true;
        } else if matches!(ch, '\'' | '’')
            && in_latin_word
            && chars.peek().is_some_and(|next| next.is_alphabetic())
        {
            continue;
        } else if in_latin_word {
            words += 1;
            in_latin_word = false;
        }
    }
    if in_latin_word {
        words += 1;
    }
    words
}

pub(super) fn is_cjk_char(ch: char) -> bool {
    matches!(
        ch,
        '\u{3040}'..='\u{30FF}'
            | '\u{3400}'..='\u{4DBF}'
            | '\u{4E00}'..='\u{9FFF}'
            | '\u{AC00}'..='\u{D7AF}'
            | '\u{F900}'..='\u{FAFF}'
            | '\u{20000}'..='\u{2CEAF}'
    )
}
