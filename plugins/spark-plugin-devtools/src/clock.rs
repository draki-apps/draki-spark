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

pub(crate) fn uuid_hits(bytes: Option<[u8; 16]>) -> Vec<DevHit> {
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

pub(crate) fn parse_epoch(raw: &str) -> Result<(i64, bool), String> {
    let raw = raw.trim();
    let digits = raw.trim_start_matches('+').trim_start_matches('-');
    if digits.is_empty() || !digits.chars().all(|ch| ch.is_ascii_digit()) {
        return Err("epoch must be an integer".into());
    }
    let value: i64 = raw.parse().map_err(|_| "epoch out of range".to_string())?;
    Ok((value, digits.len() >= 13))
}

pub(crate) fn format_unix_utc(secs: i64) -> Result<String, String> {
    if !(-62_167_219_200..=253_402_300_799).contains(&secs) {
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
    if !(1..=9_999).contains(&year) || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return Err("timestamp out of range".into());
    }
    let year = i32::try_from(year).map_err(|_| "timestamp out of range".to_string())?;
    let month = u32::try_from(month).map_err(|_| "timestamp out of range".to_string())?;
    let day = u32::try_from(day).map_err(|_| "timestamp out of range".to_string())?;
    Ok((year, month, day))
}
