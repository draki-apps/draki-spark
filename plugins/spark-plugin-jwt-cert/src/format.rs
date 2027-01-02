//! Time and claim formatting shared by JWT and certificates.

use std::time::{SystemTime, UNIX_EPOCH};

use crown::pki::asn1::Asn1Time;
use serde_json::Value;

const MIN_ASN1_UNIX: i64 = -62_167_219_200;
const MAX_ASN1_UNIX: i64 = 253_402_300_799;

pub fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| i64::try_from(duration.as_secs()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

pub(super) fn format_unix(timestamp: i64) -> String {
    if (MIN_ASN1_UNIX..=MAX_ASN1_UNIX).contains(&timestamp) {
        let time = Asn1Time::from_unix(timestamp, true);
        format!(
            "{:04}-{:02}-{:02} {:02}:{:02}:{:02} UTC",
            time.year, time.month, time.day, time.hour, time.minute, time.second
        )
    } else {
        format!("unix:{timestamp}")
    }
}

pub(super) fn expiry_text(exp: Option<i64>, nbf: Option<i64>, now_secs: i64) -> String {
    if let Some(exp) = exp
        && now_secs >= exp
    {
        let delta = now_secs.saturating_sub(exp);
        return if delta == 0 {
            "Expired just now".to_owned()
        } else {
            format!("Expired {} ago", format_span(delta))
        };
    }
    if let Some(nbf) = nbf
        && now_secs < nbf
    {
        return format!("Valid in {}", format_span(nbf.saturating_sub(now_secs)));
    }
    match exp {
        Some(exp) => format!("Expires in {}", format_span(exp.saturating_sub(now_secs))),
        None => "No expiry".to_owned(),
    }
}

pub(super) fn format_span(total_secs: i64) -> String {
    let total = total_secs.max(0);
    let days = total / 86_400;
    let hours = (total % 86_400) / 3_600;
    let minutes = (total % 3_600) / 60;
    let seconds = total % 60;
    if days > 0 {
        if hours > 0 {
            format!("{days}d {hours}h")
        } else {
            format!("{days}d")
        }
    } else if hours > 0 {
        if minutes > 0 {
            format!("{hours}h {minutes}m")
        } else {
            format!("{hours}h")
        }
    } else if minutes > 0 {
        format!("{minutes}m")
    } else {
        format!("{seconds}s")
    }
}

pub(super) fn jwt_badge(
    unsigned: bool,
    exp: Option<i64>,
    nbf: Option<i64>,
    now_secs: i64,
) -> &'static str {
    if unsigned {
        "Unsigned"
    } else if exp.is_some_and(|exp| now_secs >= exp) {
        "Expired"
    } else if nbf.is_some_and(|nbf| now_secs < nbf) {
        "Not yet valid"
    } else {
        "Valid"
    }
}

pub(super) fn pretty_object(bytes: &[u8]) -> Option<String> {
    let value: Value = serde_json::from_slice(bytes).ok()?;
    if !value.is_object() {
        return None;
    }
    serde_json::to_string_pretty(&value).ok()
}

pub(super) fn claim_text(value: &Value) -> Option<String> {
    match value {
        Value::Null => None,
        Value::String(text) => Some(text.clone()),
        Value::Bool(flag) => Some(flag.to_string()),
        Value::Number(number) => Some(number.to_string()),
        Value::Array(items) => {
            if items.is_empty() {
                return None;
            }
            if items.iter().all(Value::is_string) {
                Some(
                    items
                        .iter()
                        .filter_map(Value::as_str)
                        .collect::<Vec<_>>()
                        .join(", "),
                )
            } else {
                Some(value.to_string())
            }
        }
        Value::Object(_) => Some(value.to_string()),
    }
}

pub(super) fn json_i64(value: &Value) -> Option<i64> {
    if let Some(int) = value.as_i64() {
        return Some(int);
    }
    if let Some(uint) = value.as_u64() {
        return i64::try_from(uint).ok();
    }
    let float = value.as_f64()?;
    if !float.is_finite() {
        return None;
    }
    let floored = float.floor();
    if (-9.0e18..=9.0e18).contains(&floored) {
        Some(floored as i64)
    } else {
        None
    }
}

pub(super) fn blank_to_none(value: Option<String>) -> Option<String> {
    value.filter(|text| !text.trim().is_empty())
}

pub(super) fn serial_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    if bytes.is_empty() {
        return "00".to_owned();
    }
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0x0f) as usize] as char);
    }
    out
}

pub(super) fn colon_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(bytes.len().saturating_mul(3));
    for (index, byte) in bytes.iter().enumerate() {
        if index > 0 {
            out.push(':');
        }
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0x0f) as usize] as char);
    }
    out
}

pub(super) fn format_ip(bytes: &[u8]) -> String {
    match bytes {
        [a, b, c, d] => format!("{a}.{b}.{c}.{d}"),
        bytes if bytes.len() == 16 => {
            let Ok(octets) = <[u8; 16]>::try_from(bytes) else {
                return serial_hex(bytes);
            };
            std::net::Ipv6Addr::from(octets).to_string()
        }
        other => serial_hex(other),
    }
}
