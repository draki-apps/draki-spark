#![cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
//! Pure domain types, filename sanitization, `#tag` extraction, and Markdown parsing.

mod guest;
mod store;

#[cfg(test)]
mod tests;

use serde::{Deserialize, Serialize};

pub const SCRATCHPAD_FILE: &str = "scratchpad.md";
pub const META_FILE: &str = ".notes-meta.json";
pub const CLIPBOARD_FILE: &str = ".clipboard.txt";
pub const CLIPBOARD_KV_KEY: &str = "clipboard";
pub const PINNED_KV_KEY: &str = "pinned";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoteRecord {
    pub filename: String,
    pub path: String,
    pub title: String,
    pub snippet: String,
    pub content: String,
    pub tags: Vec<String>,
    pub modified_ms: u64,
    pub pinned: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct NotesMeta {
    #[serde(default)]
    pub pinned: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedDraft {
    pub explicit_title: Option<String>,
    pub body: String,
    pub force_capture: bool,
}

pub fn join_path(base: &str, child: &str) -> String {
    let win = base.contains('\\') && !base.contains('/');
    let b = base.trim_end_matches(['/', '\\']);
    let c = child.trim_start_matches(['/', '\\']);
    if win {
        format!("{b}\\{}", c.replace('/', "\\"))
    } else {
        format!("{b}/{c}")
    }
}

pub fn validate_note_filename(raw: &str) -> Result<String, String> {
    if raw.contains('\0') || raw.chars().any(char::is_control) {
        return Err("invalid control character in filename".into());
    }
    let t = raw.trim();
    let bad = ['/', '\\', ':', '*', '?', '"', '<', '>', '|'];
    if t.is_empty() || t.len() > 120 || t.starts_with('.') || t.ends_with('.') {
        return Err("invalid filename bounds or leading/trailing dot".into());
    }
    if t.contains("..") || t.chars().any(|ch| bad.contains(&ch)) {
        return Err("forbidden path character in filename".into());
    }
    let Some((raw_stem, ext)) = t
        .len()
        .checked_sub(3)
        .and_then(|split| t.split_at_checked(split))
    else {
        return Err("filename must end with .md".into());
    };
    if !ext.eq_ignore_ascii_case(".md") {
        return Err("filename must end with .md".into());
    }
    let stem = raw_stem.trim();
    if stem.is_empty() || is_windows_reserved(stem) {
        return Err("reserved or empty filename stem".into());
    }
    Ok(format!("{stem}.md"))
}

fn is_windows_reserved(stem: &str) -> bool {
    let head = stem.split('.').next().unwrap_or(stem).to_ascii_uppercase();
    let port = |p: &str| {
        head.strip_prefix(p)
            .is_some_and(|d| d.len() == 1 && d.bytes().all(|b| (b'1'..=b'9').contains(&b)))
    };
    matches!(head.as_str(), "CON" | "PRN" | "AUX" | "NUL") || port("COM") || port("LPT")
}

pub fn slug_stem(input: &str, fallback: &str) -> String {
    let (mut out, mut dash) = (String::new(), false);
    for ch in input.chars() {
        if ch.is_alphanumeric() {
            out.extend(ch.to_lowercase());
            dash = false;
        } else if (ch.is_whitespace() || matches!(ch, '-' | '_' | '/')) && !out.is_empty() && !dash
        {
            out.push('-');
            dash = true;
        }
        if out.chars().count() >= 40 {
            break;
        }
    }
    let clean = out.trim_matches(['-', '.']).to_owned();
    if clean.is_empty() {
        format!("note-{fallback}")
    } else if is_windows_reserved(&clean) {
        format!("note-{clean}")
    } else {
        clean
    }
}

pub fn format_timestamp(unix_ms: u64) -> (String, String) {
    let secs = unix_ms / 1_000;
    let z = i64::try_from(secs / 86_400).unwrap_or(0) + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = u64::try_from(z - era * 146_097).unwrap_or(0);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = i64::try_from(yoe).unwrap_or(0) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = u32::try_from(doy - (153 * mp + 2) / 5 + 1).unwrap_or(1);
    let m = u32::try_from(if mp < 10 { mp + 3 } else { mp - 9 }).unwrap_or(1);
    let yr = i32::try_from(if m <= 2 { y + 1 } else { y }).unwrap_or(1970);
    let rem = secs % 86_400;
    let (hh, mm, ss) = (rem / 3_600, (rem % 3_600) / 60, rem % 60);
    (
        format!("{yr:04}-{m:02}-{d:02} {hh:02}:{mm:02}"),
        format!("{yr:04}{m:02}{d:02}-{hh:02}{mm:02}{ss:02}"),
    )
}

pub fn extract_tags(markdown: &str) -> Vec<String> {
    let mut tags = Vec::new();
    let mut prev: Option<char> = None;
    let mut iter = markdown.char_indices().peekable();
    while let Some((idx, ch)) = iter.next() {
        let ok_prev = prev.is_none_or(|p| matches!(p, ' ' | '\t' | '\n' | '\r' | '(' | '['));
        if ch == '#' && ok_prev {
            let start = idx + ch.len_utf8();
            let Some(&(_, first_after)) = iter.peek() else {
                prev = Some(ch);
                continue;
            };
            let mut end = start;
            while let Some(&(cidx, c)) = iter.peek() {
                if c.is_alphanumeric() || matches!(c, '-' | '_' | '/') {
                    end = cidx + c.len_utf8();
                    prev = Some(c);
                    iter.next();
                } else {
                    break;
                }
            }
            if end > start && first_after.is_alphabetic() {
                let clean = markdown
                    .get(start..end)
                    .unwrap_or("")
                    .trim_end_matches(['/', '-', '_']);
                let is_hex = (clean.len() == 3 || clean.len() == 6)
                    && clean.bytes().all(|b| b.is_ascii_hexdigit())
                    && clean.bytes().any(|b| b.is_ascii_digit());
                if !clean.is_empty() && !is_hex {
                    let lower = clean.to_lowercase();
                    if !tags.contains(&lower) {
                        tags.push(lower);
                    }
                }
            } else {
                prev = Some(ch);
            }
        } else {
            prev = Some(ch);
        }
    }
    tags
}

pub fn parse_draft(raw: &str) -> ParsedDraft {
    let t = raw.trim();
    let (force_capture, rest) = t
        .strip_prefix('+')
        .or_else(|| t.strip_prefix("new:"))
        .map_or((false, t), |s| (true, s.trim()));
    if let Some((l, r)) = rest.split_once("::")
        && !l.trim().is_empty()
        && !r.trim().is_empty()
    {
        return ParsedDraft {
            explicit_title: Some(l.trim().to_owned()),
            body: r.trim().to_owned(),
            force_capture,
        };
    }
    ParsedDraft {
        explicit_title: None,
        body: rest.to_owned(),
        force_capture,
    }
}

pub fn parse_title_and_snippet(filename: &str, content: &str) -> (String, String) {
    let (mut heading, mut lines) = (None, Vec::new());
    for line in content.lines().map(str::trim).filter(|l| !l.is_empty()) {
        if heading.is_none()
            && let Some(h) = line.strip_prefix("# ")
            && !h.trim().is_empty()
        {
            heading = Some(truncate_chars(h.trim(), 64));
        } else {
            lines.push(line);
        }
    }
    let scratch = filename.eq_ignore_ascii_case(SCRATCHPAD_FILE);
    let title = heading.unwrap_or_else(|| {
        if scratch {
            "Scratchpad".into()
        } else {
            humanize_stem(filename)
        }
    });
    let raw = if scratch { lines.last() } else { lines.first() }
        .copied()
        .unwrap_or("Empty note");
    let preview = raw
        .strip_prefix("- ")
        .or_else(|| raw.strip_prefix("* "))
        .unwrap_or(raw);
    (title, truncate_chars(preview, 96))
}

pub fn humanize_stem(filename: &str) -> String {
    let stem = filename
        .strip_suffix(".md")
        .or_else(|| filename.strip_suffix(".MD"))
        .unwrap_or(filename);
    let words: Vec<String> = stem
        .split(['-', '_'])
        .filter(|p| !p.is_empty())
        .map(|p| {
            let mut c = p.chars();
            c.next()
                .map(|f| format!("{}{}", f.to_uppercase(), c.as_str()))
                .unwrap_or_default()
        })
        .collect();
    if words.is_empty() {
        stem.to_owned()
    } else {
        truncate_chars(&words.join(" "), 64)
    }
}

pub fn truncate_chars(input: &str, max_chars: usize) -> String {
    if input.chars().count() <= max_chars {
        input.to_owned()
    } else {
        let head: String = input.chars().take(max_chars.saturating_sub(1)).collect();
        format!("{head}…")
    }
}

pub fn is_note_trigger(trigger: &str) -> bool {
    matches!(
        trigger.trim().to_ascii_lowercase().as_str(),
        "note" | "notes" | "memo"
    )
}

pub fn format_tag_list(tags: &[String]) -> String {
    tags.iter()
        .map(|t| format!("#{t}"))
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn note_badge(note: &NoteRecord) -> String {
    let tags = note
        .tags
        .iter()
        .take(2)
        .map(|t| format!("#{t}"))
        .collect::<Vec<_>>()
        .join(" ");
    match (note.pinned, tags.is_empty()) {
        (true, false) => format!("Pinned · {tags}"),
        (true, true) => "Pinned".into(),
        (false, false) => tags,
        (false, true) if note.filename.eq_ignore_ascii_case(SCRATCHPAD_FILE) => "Scratchpad".into(),
        (false, true) => "Note".into(),
    }
}

pub fn collect_tag_counts(notes: &[NoteRecord]) -> Vec<(String, usize)> {
    let mut counts: Vec<(String, usize)> = Vec::new();
    for tag in notes.iter().flat_map(|n| n.tags.iter()) {
        if let Some(entry) = counts.iter_mut().find(|(name, _)| name == tag) {
            entry.1 += 1;
        } else {
            counts.push((tag.clone(), 1));
        }
    }
    counts.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    counts
}

pub struct QuickNotesPlugin;

impl spark_plugin_guest::SparkGuestPlugin for QuickNotesPlugin {
    fn info() -> spark_plugin_guest::PluginInfo {
        spark_plugin_guest::PluginInfo {
            id: "quick-notes".into(),
            name: "Quick Notes".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            description: "Capture Markdown notes, scratchpad entries, and #tags".into(),
            default_trigger: "note".into(),
            icon_key: "file".into(),
            accent_hex: "#F59E0B".into(),
            placeholder: "Search notes, filter #tag, or type text to save".into(),
        }
    }

    fn query(
        input: spark_plugin_guest::QueryInput,
    ) -> Result<Vec<spark_plugin_guest::ResultItem>, String> {
        guest::query_with(&spark_plugin_guest::WasmHost, &input)
    }

    fn execute(
        action_id: String,
        payload: String,
    ) -> Result<spark_plugin_guest::ActionOutcome, String> {
        guest::execute_with(&spark_plugin_guest::WasmHost, &action_id, &payload)
    }
}

spark_plugin_guest::export_spark_plugin!(QuickNotesPlugin);
