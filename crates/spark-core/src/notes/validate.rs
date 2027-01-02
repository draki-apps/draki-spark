use std::ffi::OsStr;
use std::path::{Component, Path};

use anyhow::bail;

use super::io::format_utc_compact_timestamp;

const MAX_NOTE_FILENAME_BYTES: usize = 255;
const MAX_SLUG_STEM_BYTES: usize = 80;
const MAX_CONFLICT_STEM_BYTES: usize = 180;
const WINDOWS_ILLEGAL_CHARS: &[char] = &['/', '\\', ':', '*', '?', '"', '<', '>', '|'];

/// Validates a canonical note ID (`<stem>.md`) against path traversal, hidden files,
/// control characters, illegal Windows characters, and Windows reserved device names.
pub fn validate_note_filename(name: &str) -> anyhow::Result<()> {
    if name.is_empty() {
        bail!("note filename cannot be empty");
    }
    if name.len() > MAX_NOTE_FILENAME_BYTES {
        bail!("note filename `{name}` exceeds {MAX_NOTE_FILENAME_BYTES} bytes");
    }
    if name.contains("..") {
        bail!("note filename `{name}` must not contain '..'");
    }
    if name.starts_with('.') {
        bail!("note filename `{name}` must not start with '.'");
    }
    if name
        .chars()
        .any(|ch| ch.is_control() || WINDOWS_ILLEGAL_CHARS.contains(&ch))
    {
        bail!("note filename `{name}` contains an illegal path or control character");
    }
    let Some(stem) = name.strip_suffix(".md") else {
        bail!("note filename `{name}` must end with `.md`");
    };
    if stem.is_empty() || stem.ends_with(' ') || stem.ends_with('.') {
        bail!("note filename `{name}` has an invalid stem");
    }
    let first_dot_segment = stem.split('.').next().unwrap_or(stem);
    if is_windows_reserved_stem(stem) || is_windows_reserved_stem(first_dot_segment) {
        bail!("note filename `{name}` uses a Windows reserved device name");
    }
    let mut components = Path::new(name).components();
    let is_single_normal = matches!(
        (components.next(), components.next()),
        (Some(Component::Normal(part)), None) if part == OsStr::new(name)
    );
    if !is_single_normal {
        bail!("note filename `{name}` is not a single relative filename");
    }
    Ok(())
}

/// Returns true if `stem` matches a Windows reserved device name (`CON`, `PRN`, `AUX`, `NUL`,
/// `COM1..=COM9`, `LPT1..=LPT9`, plus `COM0`/`LPT0`), case-insensitively.
pub fn is_windows_reserved_stem(stem: &str) -> bool {
    let trimmed = stem.trim_end_matches([' ', '.']);
    let upper = trimmed.to_ascii_uppercase();
    if matches!(upper.as_str(), "CON" | "PRN" | "AUX" | "NUL") {
        return true;
    }
    if let Some(rest) = upper
        .strip_prefix("COM")
        .or_else(|| upper.strip_prefix("LPT"))
    {
        return rest.len() == 1 && rest.as_bytes()[0].is_ascii_digit();
    }
    false
}

/// Strict `YYYY-MM-DD` calendar validation for daily notes.
pub fn validate_daily_date_ymd(date_ymd: &str) -> anyhow::Result<()> {
    let bytes = date_ymd.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        bail!("daily note date `{date_ymd}` must use YYYY-MM-DD format");
    }
    if !bytes[0..4].iter().all(u8::is_ascii_digit)
        || !bytes[5..7].iter().all(u8::is_ascii_digit)
        || !bytes[8..10].iter().all(u8::is_ascii_digit)
    {
        bail!("daily note date `{date_ymd}` must contain ASCII digits in YYYY-MM-DD format");
    }
    let year: u32 = date_ymd[0..4].parse().unwrap_or(0);
    let month: u32 = date_ymd[5..7].parse().unwrap_or(0);
    let day: u32 = date_ymd[8..10].parse().unwrap_or(0);
    if year == 0 || !(1..=12).contains(&month) {
        bail!("daily note date `{date_ymd}` has an out-of-range year or month");
    }
    let is_leap = (year.is_multiple_of(4) && !year.is_multiple_of(100)) || year.is_multiple_of(400);
    let max_day = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if is_leap => 29,
        2 => 28,
        _ => 0,
    };
    if day == 0 || day > max_day {
        bail!("daily note date `{date_ymd}` has an invalid calendar day");
    }
    Ok(())
}

pub fn is_daily_note_filename(name: &str) -> bool {
    name.strip_suffix(".md")
        .is_some_and(|stem| validate_daily_date_ymd(stem).is_ok())
}

pub fn is_conflict_note_filename(name: &str) -> bool {
    name.strip_suffix(".md")
        .is_some_and(|stem| stem.contains(".conflict-"))
}

/// Converts a user-facing title into a safe, cross-OS filename stem (supporting Unicode, CJK,
/// NFD decomposed combining marks, and emoji-only fallback timestamps).
pub fn slugify_note_stem(raw: &str, fallback_ms: i64) -> String {
    let mut slug = String::new();
    let mut pending_dash = false;
    for ch in raw.trim().chars() {
        if is_combining_mark(ch) {
            continue;
        }
        if ch.is_alphanumeric() {
            let mut normalized = String::new();
            for lower in ch.to_lowercase() {
                if lower.is_alphanumeric() {
                    normalized.push(lower);
                }
            }
            if normalized.is_empty() {
                continue;
            }
            let needed = normalized.len() + usize::from(pending_dash && !slug.is_empty());
            if slug.len() + needed > MAX_SLUG_STEM_BYTES {
                break;
            }
            if pending_dash && !slug.is_empty() {
                slug.push('-');
            }
            pending_dash = false;
            slug.push_str(&normalized);
        } else if !slug.is_empty() {
            pending_dash = true;
        }
    }
    let trimmed = slug.trim_matches(['-', '.', ' ']);
    if trimmed.is_empty() {
        return format!("note-{}", format_utc_compact_timestamp(fallback_ms));
    }
    if is_windows_reserved_stem(trimmed) {
        return format!("note-{trimmed}");
    }
    trimmed.to_string()
}

/// Builds a bounded, validated `<stem>.conflict-<YYYYMMDD-HHMMSS>.md` filename.
pub fn format_conflict_filename(id: &str, timestamp_ms: i64, suffix: Option<u32>) -> String {
    let raw_stem = id.strip_suffix(".md").unwrap_or(id);
    let base_stem = raw_stem
        .split_once(".conflict-")
        .map_or(raw_stem, |(head, _)| head);
    let bounded = truncate_utf8_stem(base_stem, MAX_CONFLICT_STEM_BYTES);
    let first_dot = bounded.split('.').next().unwrap_or(bounded);
    let safe_stem = if bounded.is_empty() {
        "note".to_string()
    } else if is_windows_reserved_stem(bounded) || is_windows_reserved_stem(first_dot) {
        format!("note-{bounded}")
    } else {
        bounded.to_string()
    };
    let stamp = format_utc_compact_timestamp(timestamp_ms);
    match suffix {
        Some(n) if n >= 2 => format!("{safe_stem}.conflict-{stamp}-{n}.md"),
        _ => format!("{safe_stem}.conflict-{stamp}.md"),
    }
}

fn truncate_utf8_stem(text: &str, max_bytes: usize) -> &str {
    let mut end = text.len().min(max_bytes);
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    text[..end].trim_matches(['-', '.', ' '])
}

fn is_combining_mark(ch: char) -> bool {
    matches!(
        ch,
        '\u{0300}'..='\u{036F}'
            | '\u{1AB0}'..='\u{1AFF}'
            | '\u{1DC0}'..='\u{1DFF}'
            | '\u{20D0}'..='\u{20FF}'
            | '\u{3099}'..='\u{309A}'
            | '\u{FE20}'..='\u{FE2F}'
    )
}
