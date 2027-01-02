use crate::clock::{format_unix_utc, parse_epoch, parse_iso8601};
use crate::codec::{b64_decode, b64_encode, hex_encode, sha256, url_decode, url_encode};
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

pub(crate) fn b64_hits(text: &str) -> Vec<DevHit> {
    if let Some((sub, rest)) = text.split_once(char::is_whitespace) {
        let rest = rest.trim();
        if !rest.is_empty() {
            match sub.to_ascii_lowercase().as_str() {
                "encode" | "enc" => {
                    return vec![encode_hit(
                        "b64",
                        "Base64",
                        "B64",
                        &b64_encode(rest.as_bytes()),
                        rest.len(),
                    )];
                }
                "decode" | "dec" => return vec![decode_b64_hit(rest)],
                _ => {}
            }
        }
    }
    vec![encode_hit(
        "b64",
        "Base64",
        "B64",
        &b64_encode(text.as_bytes()),
        text.len(),
    )]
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

pub(crate) fn url_hits(text: &str) -> Vec<DevHit> {
    if let Some((sub, rest)) = text.split_once(char::is_whitespace) {
        let rest = rest.trim();
        if !rest.is_empty() {
            match sub.to_ascii_lowercase().as_str() {
                "encode" | "enc" => {
                    return vec![encode_hit(
                        "url",
                        "URL encode",
                        "URL",
                        &url_encode(rest),
                        rest.len(),
                    )];
                }
                "decode" | "dec" => return vec![decode_url_hit(rest)],
                _ => {}
            }
        }
    }
    let encoded = url_encode(text);
    if has_percent_escape(text)
        && let Ok(decoded) = url_decode(text)
        && decoded != text
    {
        let mut enc_hit = encode_hit("url", "URL encode", "URL", &encoded, text.len());
        enc_hit.score = 900;
        return vec![
            encode_hit("urld", "URL decode", "URL", &decoded, text.len()),
            enc_hit,
        ];
    }
    vec![encode_hit("url", "URL encode", "URL", &encoded, text.len())]
}

fn has_percent_escape(text: &str) -> bool {
    let bytes = text.as_bytes();
    bytes
        .windows(3)
        .any(|w| w[0] == b'%' && w[1].is_ascii_hexdigit() && w[2].is_ascii_hexdigit())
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
    let arg = rest.trim();
    if arg.is_empty() || arg.eq_ignore_ascii_case("now") {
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
    if let Ok((value, millis)) = parse_epoch(arg) {
        let secs = if millis {
            value.div_euclid(1000)
        } else {
            value
        };
        return match format_unix_utc(secs) {
            Ok(iso) => {
                let subtitle = if millis {
                    format!("UTC ISO-8601 · from Unix milliseconds {value}")
                } else {
                    format!("UTC ISO-8601 · from Unix seconds {value}")
                };
                vec![copy_value("dev-ts-iso", &iso, &subtitle, "ISO", 1_000)]
            }
            Err(err) => vec![error_hit("ts", "Invalid timestamp", err)],
        };
    }
    match parse_iso8601(arg) {
        Ok((utc_secs, utc_millis)) => {
            let iso = format_unix_utc(utc_secs).unwrap_or_else(|err| err);
            vec![
                copy_value(
                    "dev-ts-secs",
                    &utc_secs.to_string(),
                    &format!("Unix timestamp · seconds · {iso}"),
                    "TS",
                    1_000,
                ),
                copy_value(
                    "dev-ts-millis",
                    &utc_millis.to_string(),
                    "Unix timestamp · milliseconds",
                    "TS",
                    900,
                ),
                copy_value("dev-ts-iso", &iso, "UTC ISO-8601 · normalized", "ISO", 800),
            ]
        }
        Err(err) => vec![error_hit("ts", "Invalid timestamp", err)],
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum JsonMode {
    All,
    Format,
    Minify,
    Validate,
}

fn split_json_subcommand(text: &str) -> (JsonMode, &str) {
    let trimmed = text.trim();
    if let Some((head, tail)) = trimmed.split_once(char::is_whitespace) {
        let tail = tail.trim();
        if !tail.is_empty() {
            match head.to_ascii_lowercase().as_str() {
                "format" | "fmt" | "pretty" => return (JsonMode::Format, tail),
                "minify" | "min" | "compact" => return (JsonMode::Minify, tail),
                "validate" | "check" | "lint" => return (JsonMode::Validate, tail),
                _ => {}
            }
        }
    }
    (JsonMode::All, trimmed)
}

fn json_shape_summary(value: &serde_json::Value, byte_len: usize) -> String {
    let shape = match value {
        serde_json::Value::Object(map) => format!("object · {} keys", map.len()),
        serde_json::Value::Array(items) => format!("array · {} items", items.len()),
        serde_json::Value::String(s) => format!("string · {} chars", s.chars().count()),
        serde_json::Value::Number(_) => "number".into(),
        serde_json::Value::Bool(b) => format!("boolean ({b})"),
        serde_json::Value::Null => "null".into(),
    };
    format!("Valid JSON · {shape} · {byte_len} bytes")
}

pub(crate) fn json_hits(text: &str) -> Vec<DevHit> {
    let (mode, raw) = split_json_subcommand(text);
    let value: serde_json::Value = match serde_json::from_str(raw) {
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
    let summary = json_shape_summary(&value, raw.len());
    let pretty_hit = DevHit {
        id: "dev-json-pretty".into(),
        title: "Pretty JSON".into(),
        subtitle: one_line(&pretty, 90),
        badge: Some("JSON".into()),
        autocomplete: None,
        preview: Some(pretty.clone()),
        copy_text: pretty.clone(),
        score: 1_000,
    };
    let mini_hit = DevHit {
        id: "dev-json-mini".into(),
        title: "Minified JSON".into(),
        subtitle: one_line(&mini, 90),
        badge: Some("JSON".into()),
        autocomplete: None,
        preview: Some(mini.clone()),
        copy_text: mini.clone(),
        score: 900,
    };
    let valid_hit = DevHit {
        id: "dev-json-valid".into(),
        title: "Valid JSON".into(),
        subtitle: summary.clone(),
        badge: Some("OK".into()),
        autocomplete: None,
        preview: Some(format!("{summary}\n\n{pretty}")),
        copy_text: mini,
        score: 800,
    };
    match mode {
        JsonMode::Format => vec![pretty_hit],
        JsonMode::Minify => {
            let mut hit = mini_hit;
            hit.score = 1_000;
            vec![hit]
        }
        JsonMode::Validate => {
            let mut hit = valid_hit;
            hit.score = 1_000;
            vec![hit]
        }
        JsonMode::All => vec![pretty_hit, mini_hit, valid_hit],
    }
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
    let mut out = String::with_capacity(value.len().min(max_chars.saturating_mul(4)));
    let mut count = 0_usize;
    let mut pending_space = false;
    for ch in value.chars() {
        if ch.is_whitespace() {
            if !out.is_empty() {
                pending_space = true;
            }
            continue;
        }
        if count >= max_chars {
            out.push('…');
            break;
        }
        if pending_space {
            out.push(' ');
            count += 1;
            pending_space = false;
            if count >= max_chars {
                out.push('…');
                break;
            }
        }
        out.push(ch);
        count += 1;
    }
    if out.is_empty() {
        "(empty)".into()
    } else {
        out
    }
}
