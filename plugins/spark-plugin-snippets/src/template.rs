//! Snippet placeholder parsing and token expansion unified with `spark-core`.

#[cfg(test)]
use std::collections::BTreeMap;
use std::collections::HashMap;
use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hasher};
use std::sync::atomic::{AtomicU64, Ordering};

#[cfg(test)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SnippetPlaceholder {
    pub index: u32,
    pub label: String,
    pub default_value: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClockParts {
    pub date: String,
    pub time: String,
    pub datetime: String,
}

enum Piece<'a> {
    Text(&'a str),
    Dollar,
    Stop { index: u32, default_text: &'a str },
}

#[cfg(test)]
pub fn parse_placeholders(body: &str) -> Vec<SnippetPlaceholder> {
    let mut found = BTreeMap::<u32, SnippetPlaceholder>::new();
    for piece in pieces(body) {
        let Piece::Stop {
            index,
            default_text,
        } = piece
        else {
            continue;
        };
        if index == 0 {
            continue;
        }
        let default_value = unescape_dollars(default_text);
        let label = if default_value.is_empty() {
            format!("Field {index}")
        } else {
            default_value.clone()
        };
        match found.get_mut(&index) {
            Some(existing) if existing.default_value.is_empty() && !default_value.is_empty() => {
                existing.default_value = default_value;
                existing.label = label;
            }
            Some(_) => {}
            None => {
                found.insert(
                    index,
                    SnippetPlaceholder {
                        index,
                        label,
                        default_value,
                    },
                );
            }
        }
    }
    found.into_values().collect()
}

pub fn has_placeholders(body: &str) -> bool {
    body.contains('$')
        && pieces(body)
            .into_iter()
            .any(|piece| matches!(piece, Piece::Stop { index, .. } if index != 0))
}

pub fn render_live(
    body: &str,
    values: &HashMap<u32, String>,
    now_unix_ms: u64,
    clipboard: Option<&str>,
) -> String {
    let clock = clock_from_unix_ms(now_unix_ms);
    let uuid = if body.contains("{uuid}") {
        uuid_v4(now_unix_ms)
    } else {
        String::new()
    };
    render_tokens(
        body,
        values,
        &clock.date,
        &clock.time,
        &clock.datetime,
        &uuid,
        clipboard,
    )
}

#[cfg(test)]
pub fn render(body: &str, values: &HashMap<u32, String>, date: &str, time: &str) -> String {
    let datetime = format!("{date} {time}");
    let uuid = if body.contains("{uuid}") {
        uuid_v4(0)
    } else {
        String::new()
    };
    render_tokens(body, values, date, time, &datetime, &uuid, None)
}

pub fn render_tokens(
    body: &str,
    values: &HashMap<u32, String>,
    date: &str,
    time: &str,
    datetime: &str,
    uuid: &str,
    clipboard: Option<&str>,
) -> String {
    let mut rendered = substitute_placeholders(body, values);
    if !rendered.contains('{') {
        return rendered;
    }
    if rendered.contains("{datetime}") {
        rendered = rendered.replace("{datetime}", datetime);
    }
    if rendered.contains("{date}") {
        rendered = rendered.replace("{date}", date);
    }
    if rendered.contains("{time}") {
        rendered = rendered.replace("{time}", time);
    }
    if rendered.contains("{uuid}") {
        rendered = rendered.replace("{uuid}", uuid);
    }
    if rendered.contains("{clipboard}") {
        rendered = rendered.replace("{clipboard}", clipboard.unwrap_or(""));
    }
    rendered
}

pub fn clock_from_unix_ms(now_unix_ms: u64) -> ClockParts {
    let unix = i64::try_from(now_unix_ms / 1_000).unwrap_or(i64::MAX);
    let days = unix.div_euclid(86_400);
    let secs = unix.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    let hour = secs / 3_600;
    let minute = (secs % 3_600) / 60;
    let second = secs % 60;
    let date = format!("{year:04}-{month:02}-{day:02}");
    let time = format!("{hour:02}:{minute:02}:{second:02}");
    let datetime = format!("{date} {time}");
    ClockParts {
        date,
        time,
        datetime,
    }
}

fn civil_from_days(days: i64) -> (i32, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = (if mp < 10 { mp + 3 } else { mp - 9 }) as u32;
    let year = (if month <= 2 { year + 1 } else { year }) as i32;
    (year, month, day)
}

pub fn uuid_v4(seed_ms: u64) -> String {
    static COUNTER: AtomicU64 = AtomicU64::new(1);
    let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
    let hi = hash_entropy(seed_ms, seq, 0x9e37_79b9_7f4a_7c15);
    let lo = hash_entropy(seed_ms.rotate_left(17), seq, 0xbf58_476d_1ce4_e5b9);
    let mut bytes = [0_u8; 16];
    bytes[..8].copy_from_slice(&hi.to_le_bytes());
    bytes[8..].copy_from_slice(&lo.to_le_bytes());
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    format!(
        "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        bytes[0],
        bytes[1],
        bytes[2],
        bytes[3],
        bytes[4],
        bytes[5],
        bytes[6],
        bytes[7],
        bytes[8],
        bytes[9],
        bytes[10],
        bytes[11],
        bytes[12],
        bytes[13],
        bytes[14],
        bytes[15],
    )
}

fn hash_entropy(seed_ms: u64, seq: u64, salt: u64) -> u64 {
    let mut hasher = RandomState::new().build_hasher();
    hasher.write_u64(seed_ms ^ salt);
    hasher.write_u64(seq.wrapping_mul(0x94d0_49bb_1331_11eb));
    hasher.finish()
}

fn substitute_placeholders(body: &str, values: &HashMap<u32, String>) -> String {
    let mut rendered = String::with_capacity(body.len());
    for piece in pieces(body) {
        match piece {
            Piece::Text(text) => rendered.push_str(text),
            Piece::Dollar => rendered.push('$'),
            Piece::Stop {
                index,
                default_text,
            } => {
                if index == 0 {
                    continue;
                }
                if let Some(value) = values.get(&index) {
                    rendered.push_str(value);
                } else {
                    rendered.push_str(&unescape_dollars(default_text));
                }
            }
        }
    }
    rendered
}

fn pieces(body: &str) -> Vec<Piece<'_>> {
    let mut out = Vec::new();
    let bytes = body.as_bytes();
    let mut index = 0;
    let mut text_at = 0;
    while index < bytes.len() {
        if bytes[index] == b'\\' && index + 1 < bytes.len() && bytes[index + 1] == b'$' {
            push_text(body, text_at, index, &mut out);
            out.push(Piece::Dollar);
            index += 2;
            text_at = index;
            continue;
        }
        if bytes[index] == b'$'
            && let Some((end, stop_index, default_range)) = parse_stop(body, index)
        {
            push_text(body, text_at, index, &mut out);
            out.push(Piece::Stop {
                index: stop_index,
                default_text: &body[default_range],
            });
            index = end;
            text_at = end;
            continue;
        }
        index += 1;
    }
    push_text(body, text_at, body.len(), &mut out);
    out
}

fn push_text<'a>(body: &'a str, start: usize, end: usize, out: &mut Vec<Piece<'a>>) {
    if start < end {
        out.push(Piece::Text(&body[start..end]));
    }
}

fn parse_stop(body: &str, dollar_at: usize) -> Option<(usize, u32, std::ops::Range<usize>)> {
    let bytes = body.as_bytes();
    let next = dollar_at + 1;
    if next >= bytes.len() {
        return None;
    }
    if bytes[next] == b'{' {
        return parse_braced(body, dollar_at);
    }
    let (end, index) = parse_number(bytes, next)?;
    Some((end, index, end..end))
}

fn parse_braced(body: &str, dollar_at: usize) -> Option<(usize, u32, std::ops::Range<usize>)> {
    let bytes = body.as_bytes();
    let (mut cursor, index) = parse_number(bytes, dollar_at + 2)?;
    if cursor >= bytes.len() {
        return None;
    }
    if bytes[cursor] == b'}' {
        return Some((cursor + 1, index, cursor..cursor));
    }
    if bytes[cursor] != b':' {
        return None;
    }
    cursor += 1;
    let default_start = cursor;
    let mut depth = 1usize;
    while cursor < bytes.len() {
        if bytes[cursor] == b'\\' && cursor + 1 < bytes.len() && bytes[cursor + 1] == b'$' {
            cursor += 2;
            continue;
        }
        if bytes[cursor] == b'{' {
            depth += 1;
        } else if bytes[cursor] == b'}' {
            depth -= 1;
            if depth == 0 {
                return Some((cursor + 1, index, default_start..cursor));
            }
        }
        cursor += 1;
    }
    None
}

fn parse_number(bytes: &[u8], start: usize) -> Option<(usize, u32)> {
    if start >= bytes.len() || !bytes[start].is_ascii_digit() {
        return None;
    }
    let mut cursor = start;
    let mut index = 0u32;
    while cursor < bytes.len() && bytes[cursor].is_ascii_digit() {
        let digit = u32::from(bytes[cursor] - b'0');
        index = index.checked_mul(10)?.checked_add(digit)?;
        cursor += 1;
    }
    Some((cursor, index))
}

fn unescape_dollars(text: &str) -> String {
    if !text.contains("\\$") {
        return text.to_owned();
    }
    let mut rendered = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(found) = rest.find("\\$") {
        rendered.push_str(&rest[..found]);
        rendered.push('$');
        rest = &rest[found + 2..];
    }
    rendered.push_str(rest);
    rendered
}
