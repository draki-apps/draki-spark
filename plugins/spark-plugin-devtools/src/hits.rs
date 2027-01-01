use crate::clock::{format_unix_utc, parse_epoch};
use crate::codec::{b64_decode, hex_encode, sha256, url_decode};
use crate::color::{format_floats, format_hex, format_hsl, format_rgb, parse_color};
use crate::commands::{DevHit, error_hit};

pub(crate) fn encode_hit(
    id: &str,
    label: &str,
    badge: &str,
    value: &str,
    input_len: usize,
) -> DevHit {
    DevHit {
        id: format!("dev-{id}"),
        title: one_line(value, 80),
        subtitle: format!("{label} · {input_len} bytes"),
        badge: Some(badge.into()),
        autocomplete: None,
        preview: Some(value.into()),
        copy_text: value.into(),
        score: 1_000,
    }
}

pub(crate) fn decode_b64_hit(text: &str) -> DevHit {
    match b64_decode(text) {
        Ok(bytes) => match String::from_utf8(bytes) {
            Ok(decoded) => encode_hit("b64d", "Base64 decode", "B64", &decoded, text.len()),
            Err(err) => {
                let hex = hex_encode(&err.into_bytes(), false);
                encode_hit("b64d", "Base64 decode · hex", "HEX", &hex, text.len())
            }
        },
        Err(err) => error_hit("b64d", "Invalid Base64", err),
    }
}

pub(crate) fn decode_url_hit(text: &str) -> DevHit {
    match url_decode(text) {
        Ok(decoded) => encode_hit("urld", "URL decode", "URL", &decoded, text.len()),
        Err(err) => error_hit("urld", "Invalid URL encoding", err),
    }
}

pub(crate) fn sha_hits(text: &str) -> Vec<DevHit> {
    let digest = sha256(text.as_bytes());
    let lower = hex_encode(&digest, false);
    let upper = hex_encode(&digest, true);
    vec![
        copy_value("dev-sha256", &lower, "SHA-256 · lowercase", "SHA", 1_000),
        copy_value(
            "dev-sha256-upper",
            &upper,
            "SHA-256 · uppercase",
            "SHA",
            900,
        ),
    ]
}

pub(crate) fn color_hits(text: &str) -> Vec<DevHit> {
    let rgb = match parse_color(text) {
        Ok(rgb) => rgb,
        Err(err) => return vec![error_hit("color", "Invalid color", err)],
    };
    let specs = [
        ("dev-color-hex", "HEX", format_hex(rgb), 1_000),
        ("dev-color-rgb", "RGB", format_rgb(rgb), 900),
        ("dev-color-hsl", "HSL", format_hsl(rgb), 800),
        ("dev-color-float", "FLOAT", format_floats(rgb), 700),
    ];
    specs
        .into_iter()
        .map(|(id, badge, value, score)| {
            copy_value(id, &value, &format!("{badge} · {text}"), badge, score)
        })
        .collect()
}

pub(crate) fn copy_value(id: &str, value: &str, subtitle: &str, badge: &str, score: i64) -> DevHit {
    DevHit {
        id: id.into(),
        title: one_line(value, 96),
        subtitle: subtitle.into(),
        badge: Some(badge.into()),
        autocomplete: None,
        preview: Some(value.into()),
        copy_text: value.into(),
        score,
    }
}

pub(crate) fn timestamp_hits(rest: &str, now_secs: u64, now_millis: u128) -> Vec<DevHit> {
    if rest.is_empty() {
        let secs = i64::try_from(now_secs).unwrap_or(0);
        let iso = format_unix_utc(secs).unwrap_or_else(|err| err);
        return vec![
            copy_value(
                "dev-ts-secs",
                &now_secs.to_string(),
                "Unix timestamp · seconds",
                "TS",
                1_000,
            ),
            copy_value(
                "dev-ts-millis",
                &now_millis.to_string(),
                "Unix timestamp · milliseconds",
                "TS",
                900,
            ),
            copy_value("dev-ts-iso", &iso, "UTC ISO-8601", "ISO", 800),
        ];
    }
    match parse_epoch(rest) {
        Ok((value, millis)) => {
            let secs = if millis {
                value.div_euclid(1000)
            } else {
                value
            };
            match format_unix_utc(secs) {
                Ok(iso) => {
                    let subtitle = if millis {
                        format!("UTC ISO-8601 · from Unix milliseconds {value}")
                    } else {
                        format!("UTC ISO-8601 · from Unix seconds {value}")
                    };
                    vec![copy_value("dev-ts-iso", &iso, &subtitle, "ISO", 1_000)]
                }
                Err(err) => vec![error_hit("ts", "Invalid timestamp", err)],
            }
        }
        Err(err) => vec![error_hit("ts", "Invalid timestamp", err)],
    }
}

pub(crate) fn json_hits(text: &str) -> Vec<DevHit> {
    let value: serde_json::Value = match serde_json::from_str(text) {
        Ok(value) => value,
        Err(err) => return vec![error_hit("json", "Invalid JSON", err.to_string())],
    };
    let pretty = match serde_json::to_string_pretty(&value) {
        Ok(pretty) => pretty,
        Err(err) => return vec![error_hit("json", "Invalid JSON", err.to_string())],
    };
    let mini = match serde_json::to_string(&value) {
        Ok(mini) => mini,
        Err(err) => return vec![error_hit("json", "Invalid JSON", err.to_string())],
    };
    vec![
        DevHit {
            id: "dev-json-pretty".into(),
            title: "Pretty JSON".into(),
            subtitle: one_line(&pretty, 90),
            badge: Some("JSON".into()),
            autocomplete: None,
            preview: Some(pretty.clone()),
            copy_text: pretty,
            score: 1_000,
        },
        DevHit {
            id: "dev-json-mini".into(),
            title: "Minified JSON".into(),
            subtitle: one_line(&mini, 90),
            badge: Some("JSON".into()),
            autocomplete: None,
            preview: Some(mini.clone()),
            copy_text: mini,
            score: 900,
        },
    ]
}

pub(crate) fn split_command(terms: &str) -> (String, String) {
    let terms = terms.trim();
    if let Some((command, rest)) = terms.split_once(char::is_whitespace) {
        (command.to_ascii_lowercase(), rest.trim().to_string())
    } else {
        (terms.to_ascii_lowercase(), String::new())
    }
}

pub(crate) fn bounded_limit(limit: u32, default: usize, max: usize) -> usize {
    let chosen = if limit == 0 {
        default
    } else {
        usize::try_from(limit).unwrap_or(max)
    };
    chosen.clamp(1, max)
}

pub(crate) fn one_line(value: &str, max_chars: usize) -> String {
    let flat = value.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut out = String::new();
    for (index, ch) in flat.chars().enumerate() {
        if index >= max_chars {
            out.push('…');
            break;
        }
        out.push(ch);
    }
    if out.is_empty() {
        "(empty)".into()
    } else {
        out
    }
}
