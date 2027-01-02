use crate::codec::hex_encode;
use crate::commands::{DevHit, error_hit};
use crate::hits::copy_value;

pub(crate) struct UuidText {
    pub lower: String,
    pub upper: String,
    pub compact: String,
}

pub(crate) fn uuid_v4_from_bytes(mut bytes: [u8; 16]) -> UuidText {
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    format_uuid_bytes(bytes)
}

fn format_uuid_bytes(bytes: [u8; 16]) -> UuidText {
    let compact = hex_encode(&bytes, false);
    let lower = format!(
        "{}-{}-{}-{}-{}",
        &compact[0..8],
        &compact[8..12],
        &compact[12..16],
        &compact[16..20],
        &compact[20..32]
    );
    UuidText {
        upper: lower.to_ascii_uppercase(),
        compact,
        lower,
    }
}

pub(crate) fn uuid_hits(rest: &str, bytes: Option<[u8; 16]>) -> Vec<DevHit> {
    let arg = rest.trim();
    if arg.eq_ignore_ascii_case("nil") {
        let nil = format_uuid_bytes([0u8; 16]);
        return vec![
            copy_value(
                "dev-uuid-nil",
                &nil.lower,
                "Nil UUID (all zeros)",
                "UUID",
                1_000,
            ),
            copy_value(
                "dev-uuid-nil-compact",
                &nil.compact,
                "Nil UUID · compact",
                "UUID",
                900,
            ),
        ];
    }
    if !arg.is_empty() && !arg.eq_ignore_ascii_case("v4") {
        return inspect_uuid_hits(arg);
    }
    let Some(bytes) = bytes else {
        return vec![error_hit(
            "uuid",
            "Randomness unavailable",
            "Could not read WASI randomness",
        )];
    };
    let uuid = uuid_v4_from_bytes(bytes);
    vec![
        copy_value("dev-uuid", &uuid.lower, "UUID v4", "UUID", 1_000),
        copy_value(
            "dev-uuid-upper",
            &uuid.upper,
            "UUID v4 · uppercase",
            "UUID",
            900,
        ),
        copy_value(
            "dev-uuid-compact",
            &uuid.compact,
            "UUID v4 · compact",
            "UUID",
            800,
        ),
    ]
}

fn inspect_uuid_hits(raw: &str) -> Vec<DevHit> {
    let hex_only: String = raw.chars().filter(|ch| *ch != '-').collect();
    let valid_hyphens = raw.len() == 32
        || (raw.len() == 36
            && raw.as_bytes()[8] == b'-'
            && raw.as_bytes()[13] == b'-'
            && raw.as_bytes()[18] == b'-'
            && raw.as_bytes()[23] == b'-');
    if !valid_hyphens || hex_only.len() != 32 || !hex_only.chars().all(|c| c.is_ascii_hexdigit()) {
        return vec![error_hit(
            "uuid",
            "Invalid UUID",
            "Expected `uuid`, `uuid v4`, `uuid nil`, or a 32-hex-digit UUID",
        )];
    }
    let lower_hex = hex_only.to_ascii_lowercase();
    let canonical = format!(
        "{}-{}-{}-{}-{}",
        &lower_hex[0..8],
        &lower_hex[8..12],
        &lower_hex[12..16],
        &lower_hex[16..20],
        &lower_hex[20..32]
    );
    let version_label = if lower_hex.chars().all(|c| c == '0') {
        "Nil UUID".to_owned()
    } else {
        let ver = &lower_hex[12..13];
        format!("Valid UUID v{ver}")
    };
    let upper = canonical.to_ascii_uppercase();
    vec![
        copy_value(
            "dev-uuid-canonical",
            &canonical,
            &format!("{version_label} · canonical lowercase"),
            "UUID",
            1_000,
        ),
        copy_value(
            "dev-uuid-upper",
            &upper,
            &format!("{version_label} · uppercase"),
            "UUID",
            900,
        ),
        copy_value(
            "dev-uuid-compact",
            &lower_hex,
            &format!("{version_label} · compact"),
            "UUID",
            800,
        ),
    ]
}

pub(crate) fn parse_epoch(raw: &str) -> Result<(i64, bool), String> {
    let raw = raw.trim();
    let digits = raw.trim_start_matches('+').trim_start_matches('-');
    if digits.is_empty() || !digits.chars().all(|ch| ch.is_ascii_digit()) {
        return Err("expected Unix epoch integer or ISO-8601 timestamp".into());
    }
    let value: i64 = raw.parse().map_err(|_| "epoch out of range".to_string())?;
    Ok((value, digits.len() >= 13))
}

/// Parses ISO-8601 dates/timestamps (`YYYY-MM-DD`, `YYYY-MM-DDTHH:MM:SS[.sss](Z|±HH[:MM])`)
/// into `(unix_seconds, unix_milliseconds)`.
pub(crate) fn parse_iso8601(raw: &str) -> Result<(i64, i128), String> {
    let s = raw.trim();
    if s.len() < 10 {
        return Err("timestamp too short".into());
    }
    let bytes = s.as_bytes();
    if bytes[4] != b'-' || bytes[7] != b'-' {
        return Err("expected YYYY-MM-DD date prefix".into());
    }
    let year: i32 = parse_fixed_u32(&s[0..4])? as i32;
    let month: u32 = parse_fixed_u32(&s[5..7])?;
    let day: u32 = parse_fixed_u32(&s[8..10])?;
    validate_ymd(year, month, day)?;

    let rest = &s[10..];
    if rest.is_empty() {
        let secs = days_from_civil(year, month, day) * 86_400;
        return Ok((secs, i128::from(secs) * 1_000));
    }
    let sep = rest.as_bytes()[0];
    if sep != b'T' && sep != b't' && sep != b' ' {
        return Err("expected `T` or space after YYYY-MM-DD".into());
    }
    let time_and_tz = rest[1..].trim_start();
    if time_and_tz.len() < 5 || time_and_tz.as_bytes()[2] != b':' {
        return Err("expected HH:MM[:SS] time".into());
    }
    let hour = parse_fixed_u32(&time_and_tz[0..2])?;
    let minute = parse_fixed_u32(&time_and_tz[3..5])?;
    if hour > 23 || minute > 59 {
        return Err("time out of range".into());
    }
    let mut cursor = 5;
    let mut second = 0u32;
    if cursor < time_and_tz.len() && time_and_tz.as_bytes()[cursor] == b':' {
        if cursor + 3 > time_and_tz.len() {
            return Err("invalid seconds".into());
        }
        second = parse_fixed_u32(&time_and_tz[cursor + 1..cursor + 3])?;
        if second > 60 {
            return Err("seconds out of range".into());
        }
        second = second.min(59);
        cursor += 3;
    }
    let mut subsec_ms = 0i128;
    if cursor < time_and_tz.len() && matches!(time_and_tz.as_bytes()[cursor], b'.' | b',') {
        cursor += 1;
        let frac_start = cursor;
        while cursor < time_and_tz.len() && time_and_tz.as_bytes()[cursor].is_ascii_digit() {
            cursor += 1;
        }
        let frac = &time_and_tz[frac_start..cursor];
        if frac.is_empty() {
            return Err("empty fractional seconds".into());
        }
        let mut ms_digits = [b'0'; 3];
        for (i, b) in frac.bytes().take(3).enumerate() {
            ms_digits[i] = b;
        }
        let ms_val = (u32::from(ms_digits[0] - b'0') * 100)
            + (u32::from(ms_digits[1] - b'0') * 10)
            + u32::from(ms_digits[2] - b'0');
        subsec_ms = i128::from(ms_val);
    }
    let tz_str = time_and_tz[cursor..].trim();
    let tz_offset_secs = parse_tz_offset(tz_str)?;

    let days = days_from_civil(year, month, day);
    let day_secs = i64::from(hour) * 3_600 + i64::from(minute) * 60 + i64::from(second);
    let utc_secs = days
        .saturating_mul(86_400)
        .saturating_add(day_secs)
        .saturating_sub(tz_offset_secs);
    let _ = format_unix_utc(utc_secs)?;
    let utc_millis = i128::from(utc_secs) * 1_000 + subsec_ms;
    Ok((utc_secs, utc_millis))
}

fn parse_fixed_u32(slice: &str) -> Result<u32, String> {
    if slice.is_empty() || !slice.bytes().all(|b| b.is_ascii_digit()) {
        return Err("expected numeric component".into());
    }
    slice
        .parse::<u32>()
        .map_err(|_| "number out of range".into())
}

fn validate_ymd(year: i32, month: u32, day: u32) -> Result<(), String> {
    let in_bounds = (1..=9_999).contains(&year) && (1..=12).contains(&month) && day >= 1;
    if !in_bounds {
        return Err("date out of range".into());
    }
    let max_day = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if is_leap_year(year) => 29,
        2 => 28,
        _ => return Err("invalid month".into()),
    };
    if day > max_day {
        return Err(format!("day {day} out of range for {year:04}-{month:02}"));
    }
    Ok(())
}

const fn is_leap_year(year: i32) -> bool {
    (year % 4 == 0 && year % 100 != 0) || (year % 400 == 0)
}

fn parse_tz_offset(tz: &str) -> Result<i64, String> {
    if tz.is_empty() || tz.eq_ignore_ascii_case("z") || tz.eq_ignore_ascii_case("utc") {
        return Ok(0);
    }
    let sign = match tz.as_bytes()[0] {
        b'+' => 1i64,
        b'-' => -1i64,
        _ => return Err("invalid timezone offset".into()),
    };
    let rest = &tz[1..];
    let (hh, mm) = if let Some((h, m)) = rest.split_once(':') {
        (parse_fixed_u32(h)?, parse_fixed_u32(m)?)
    } else if rest.len() == 4 {
        (parse_fixed_u32(&rest[0..2])?, parse_fixed_u32(&rest[2..4])?)
    } else if rest.len() == 2 {
        (parse_fixed_u32(rest)?, 0)
    } else {
        return Err("invalid timezone offset format".into());
    };
    if hh > 23 || mm > 59 {
        return Err("timezone offset out of range".into());
    }
    Ok(sign * (i64::from(hh) * 3_600 + i64::from(mm) * 60))
}

pub(crate) fn days_from_civil(year: i32, month: u32, day: u32) -> i64 {
    let y = i64::from(year) - i64::from(month <= 2);
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = (y - era * 400) as u64;
    let m = u64::from(month);
    let shifted_m = if m > 2 { m - 3 } else { m + 9 };
    let doy = (153 * shifted_m + 2) / 5 + u64::from(day) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + (doe as i64) - 719_468
}

pub(crate) fn format_unix_utc(secs: i64) -> Result<String, String> {
    let in_bounds = (-62_167_219_200..=253_402_300_799).contains(&secs);
    if !in_bounds {
        return Err("timestamp out of range".into());
    }
    let days = secs.div_euclid(86_400);
    let tod = secs.rem_euclid(86_400) as u32;
    let hour = tod / 3_600;
    let minute = (tod % 3_600) / 60;
    let second = tod % 60;
    let (year, month, day) = civil_from_days(days)?;
    Ok(format!(
        "{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z"
    ))
}

pub(crate) fn civil_from_days(days: i64) -> Result<(i32, u32, u32), String> {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let mut year = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    if month <= 2 {
        year += 1;
    }
    let in_bounds =
        (1..=9_999).contains(&year) && (1..=12).contains(&month) && (1..=31).contains(&day);
    if !in_bounds {
        return Err("timestamp out of range".into());
    }
    let year = i32::try_from(year).map_err(|_| "timestamp out of range".to_string())?;
    let month = u32::try_from(month).map_err(|_| "timestamp out of range".to_string())?;
    let day = u32::try_from(day).map_err(|_| "timestamp out of range".to_string())?;
    Ok((year, month, day))
}
