#![cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]

pub(crate) struct DevHit {
    pub id: String,
    pub title: String,
    pub subtitle: String,
    pub badge: Option<String>,
    pub autocomplete: Option<String>,
    pub preview: Option<String>,
    pub copy_text: String,
    pub score: i64,
}

struct CommandHelp {
    id: &'static str,
    command: &'static str,
    usage: &'static str,
    summary: &'static str,
    needs_arg: bool,
}

const COMMANDS: &[CommandHelp] = &[
    CommandHelp {
        id: "uuid",
        command: "uuid",
        usage: "dev uuid",
        summary: "Random UUID v4, uppercase, and compact",
        needs_arg: false,
    },
    CommandHelp {
        id: "b64",
        command: "b64",
        usage: "dev b64 <text>",
        summary: "Base64-encode text",
        needs_arg: true,
    },
    CommandHelp {
        id: "b64d",
        command: "b64d",
        usage: "dev b64d <b64>",
        summary: "Base64-decode text",
        needs_arg: true,
    },
    CommandHelp {
        id: "url",
        command: "url",
        usage: "dev url <text>",
        summary: "Percent-encode a URL component",
        needs_arg: true,
    },
    CommandHelp {
        id: "urld",
        command: "urld",
        usage: "dev urld <text>",
        summary: "Percent-decode a URL component",
        needs_arg: true,
    },
    CommandHelp {
        id: "sha256",
        command: "sha256",
        usage: "dev sha256 <text>",
        summary: "SHA-256 hex digest",
        needs_arg: true,
    },
    CommandHelp {
        id: "color",
        command: "color",
        usage: "dev color #4285F4",
        summary: "Convert HEX and rgb() into HEX, RGB, HSL, and floats",
        needs_arg: true,
    },
    CommandHelp {
        id: "ts",
        command: "ts",
        usage: "dev ts [epoch]",
        summary: "Current time or Unix epoch as UTC ISO-8601",
        needs_arg: false,
    },
    CommandHelp {
        id: "json",
        command: "json",
        usage: "dev json <raw>",
        summary: "Pretty-print and minify JSON",
        needs_arg: true,
    },
];

#[derive(Clone, Copy)]
pub(crate) struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

pub(crate) struct UuidText {
    pub lower: String,
    pub upper: String,
    pub compact: String,
}

pub(crate) fn command_is_uuid(terms: &str) -> bool {
    split_command(terms).0 == "uuid"
}

pub(crate) fn run_dev(
    terms: &str,
    now_secs: u64,
    now_millis: u128,
    uuid_bytes: Option<[u8; 16]>,
    limit: u32,
) -> Vec<DevHit> {
    let limit = bounded_limit(limit, 12, 30);
    let (command, rest) = split_command(terms);
    let mut hits = if command.is_empty() {
        help_hits("", limit)
    } else {
        match command.as_str() {
            "uuid" => uuid_hits(uuid_bytes),
            "b64" => text_or_usage(&rest, "b64", |text| {
                vec![encode_hit(
                    "b64",
                    "Base64",
                    "B64",
                    &b64_encode(text.as_bytes()),
                    text.len(),
                )]
            }),
            "b64d" => text_or_usage(&rest, "b64d", |text| vec![decode_b64_hit(text)]),
            "url" => text_or_usage(&rest, "url", |text| {
                vec![encode_hit(
                    "url",
                    "URL encode",
                    "URL",
                    &url_encode(text),
                    text.len(),
                )]
            }),
            "urld" => text_or_usage(&rest, "urld", |text| vec![decode_url_hit(text)]),
            "sha256" => text_or_usage(&rest, "sha256", sha_hits),
            "color" => text_or_usage(&rest, "color", color_hits),
            "ts" => timestamp_hits(&rest, now_secs, now_millis),
            "json" => text_or_usage(&rest, "json", json_hits),
            _ => {
                if rest.is_empty() && COMMANDS.iter().any(|cmd| cmd.command.starts_with(&command)) {
                    help_hits(&command, limit)
                } else {
                    vec![error_hit(
                        "unknown",
                        format!("Unknown command `{command}`"),
                        "Try dev uuid, dev b64, dev sha256, dev color, dev ts, or dev json",
                    )]
                }
            }
        }
    };
    hits.truncate(limit);
    hits
}

fn text_or_usage(
    rest: &str,
    command: &str,
    build: impl FnOnce(&str) -> Vec<DevHit>,
) -> Vec<DevHit> {
    if rest.is_empty() {
        match COMMANDS.iter().find(|cmd| cmd.command == command) {
            Some(cmd) => vec![usage_hit(cmd)],
            None => vec![error_hit(
                command,
                "Missing argument",
                "This command needs text",
            )],
        }
    } else {
        build(rest)
    }
}

fn help_hits(prefix: &str, limit: usize) -> Vec<DevHit> {
    COMMANDS
        .iter()
        .filter(|cmd| prefix.is_empty() || cmd.command.starts_with(prefix))
        .take(limit)
        .enumerate()
        .map(|(index, cmd)| command_hit(cmd, "dev-help", "DEV", 1_000 - index as i64))
        .collect()
}

fn usage_hit(cmd: &CommandHelp) -> DevHit {
    command_hit(cmd, "dev-usage", "USAGE", 1_000)
}

fn command_hit(cmd: &CommandHelp, id_prefix: &str, badge: &str, score: i64) -> DevHit {
    let autocomplete = if cmd.needs_arg {
        format!("dev {} ", cmd.command)
    } else {
        format!("dev {}", cmd.command)
    };
    DevHit {
        id: format!("{id_prefix}-{}", cmd.id),
        title: cmd.usage.into(),
        subtitle: cmd.summary.into(),
        badge: Some(badge.into()),
        autocomplete: Some(autocomplete),
        preview: Some(cmd.summary.into()),
        copy_text: cmd.usage.into(),
        score,
    }
}

fn error_hit(id: &str, title: impl Into<String>, subtitle: impl Into<String>) -> DevHit {
    let subtitle = subtitle.into();
    DevHit {
        id: format!("dev-error-{id}"),
        title: title.into(),
        subtitle: subtitle.clone(),
        badge: Some("ERR".into()),
        autocomplete: None,
        preview: Some(subtitle.clone()),
        copy_text: subtitle,
        score: 1,
    }
}

fn encode_hit(id: &str, label: &str, badge: &str, value: &str, input_len: usize) -> DevHit {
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

fn decode_b64_hit(text: &str) -> DevHit {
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

fn decode_url_hit(text: &str) -> DevHit {
    match url_decode(text) {
        Ok(decoded) => encode_hit("urld", "URL decode", "URL", &decoded, text.len()),
        Err(err) => error_hit("urld", "Invalid URL encoding", err),
    }
}

fn sha_hits(text: &str) -> Vec<DevHit> {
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

fn color_hits(text: &str) -> Vec<DevHit> {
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

fn copy_value(id: &str, value: &str, subtitle: &str, badge: &str, score: i64) -> DevHit {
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

fn timestamp_hits(rest: &str, now_secs: u64, now_millis: u128) -> Vec<DevHit> {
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

fn json_hits(text: &str) -> Vec<DevHit> {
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

fn split_command(terms: &str) -> (String, String) {
    let terms = terms.trim();
    if let Some((command, rest)) = terms.split_once(char::is_whitespace) {
        (command.to_ascii_lowercase(), rest.trim().to_string())
    } else {
        (terms.to_ascii_lowercase(), String::new())
    }
}

fn bounded_limit(limit: u32, default: usize, max: usize) -> usize {
    let chosen = if limit == 0 {
        default
    } else {
        usize::try_from(limit).unwrap_or(max)
    };
    chosen.clamp(1, max)
}

fn one_line(value: &str, max_chars: usize) -> String {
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

pub(crate) fn b64_encode(data: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    let mut index = 0;
    while index + 3 <= data.len() {
        let n = ((u32::from(data[index])) << 16)
            | ((u32::from(data[index + 1])) << 8)
            | u32::from(data[index + 2]);
        push_b64(&mut out, TABLE, n, 0);
        index += 3;
    }
    let rest = data.len() - index;
    if rest == 1 {
        push_b64(&mut out, TABLE, u32::from(data[index]) << 16, 2);
    } else if rest == 2 {
        let n = (u32::from(data[index]) << 16) | (u32::from(data[index + 1]) << 8);
        push_b64(&mut out, TABLE, n, 1);
    }
    out
}

fn push_b64(out: &mut String, table: &[u8; 64], n: u32, pad: usize) {
    out.push(table[((n >> 18) & 63) as usize] as char);
    out.push(table[((n >> 12) & 63) as usize] as char);
    if pad == 2 {
        out.push('=');
        out.push('=');
    } else if pad == 1 {
        out.push(table[((n >> 6) & 63) as usize] as char);
        out.push('=');
    } else {
        out.push(table[((n >> 6) & 63) as usize] as char);
        out.push(table[(n & 63) as usize] as char);
    }
}

pub(crate) fn b64_decode(input: &str) -> Result<Vec<u8>, String> {
    let bytes: Vec<u8> = input
        .bytes()
        .filter(|byte| !byte.is_ascii_whitespace())
        .collect();
    if bytes.is_empty() {
        return Ok(Vec::new());
    }
    if !bytes.len().is_multiple_of(4) {
        return Err("invalid base64 length".into());
    }
    let mut out = Vec::with_capacity(bytes.len() / 4 * 3);
    let (four_chunks, _) = bytes.as_chunks::<4>();
    let chunks = four_chunks.len();
    for (chunk_index, chunk) in four_chunks.iter().enumerate() {
        let is_last = chunk_index + 1 == chunks;
        let mut values = [0u8; 4];
        let mut pad = 0usize;
        for (slot, byte) in chunk.iter().copied().enumerate() {
            if byte == b'=' {
                if !is_last || slot < 2 {
                    return Err("invalid base64 padding".into());
                }
                pad += 1;
            } else if pad > 0 {
                return Err("invalid base64 padding".into());
            } else {
                values[slot] =
                    b64_value(byte).ok_or_else(|| "invalid base64 character".to_string())?;
            }
        }
        let n = (u32::from(values[0]) << 18)
            | (u32::from(values[1]) << 12)
            | (u32::from(values[2]) << 6)
            | u32::from(values[3]);
        out.push((n >> 16) as u8);
        if pad < 2 {
            out.push((n >> 8) as u8);
        }
        if pad < 1 {
            out.push(n as u8);
        }
    }
    Ok(out)
}

fn b64_value(byte: u8) -> Option<u8> {
    match byte {
        b'A'..=b'Z' => Some(byte - b'A'),
        b'a'..=b'z' => Some(byte - b'a' + 26),
        b'0'..=b'9' => Some(byte - b'0' + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    }
}

pub(crate) fn url_encode(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.as_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                out.push(*byte as char)
            }
            _ => {
                out.push('%');
                out.push(HEX_UPPER[(byte >> 4) as usize] as char);
                out.push(HEX_UPPER[(byte & 0x0f) as usize] as char);
            }
        }
    }
    out
}

pub(crate) fn url_decode(value: &str) -> Result<String, String> {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            if index + 2 >= bytes.len() {
                return Err("truncated percent escape".into());
            }
            let high =
                hex_value(bytes[index + 1]).ok_or_else(|| "invalid percent escape".to_string())?;
            let low =
                hex_value(bytes[index + 2]).ok_or_else(|| "invalid percent escape".to_string())?;
            out.push((high << 4) | low);
            index += 3;
        } else {
            out.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(out).map_err(|_| "url decode is not utf-8".into())
}

const HEX_LOWER: &[u8; 16] = b"0123456789abcdef";
const HEX_UPPER: &[u8; 16] = b"0123456789ABCDEF";

pub(crate) fn sha256(data: &[u8]) -> [u8; 32] {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut state = [
        0x6a09e667u32,
        0xbb67ae85,
        0x3c6ef372,
        0xa54ff53a,
        0x510e527f,
        0x9b05688c,
        0x1f83d9ab,
        0x5be0cd19,
    ];
    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut message = Vec::with_capacity(data.len() + 72);
    message.extend_from_slice(data);
    message.push(0x80);
    while message.len() % 64 != 56 {
        message.push(0);
    }
    message.extend_from_slice(&bit_len.to_be_bytes());
    for chunk in message.as_chunks::<64>().0 {
        let mut words = [0u32; 64];
        for (word, quad) in words.iter_mut().take(16).zip(chunk.as_chunks::<4>().0) {
            *word = u32::from_be_bytes(*quad);
        }
        for index in 16..64 {
            let s0 = words[index - 15].rotate_right(7)
                ^ words[index - 15].rotate_right(18)
                ^ (words[index - 15] >> 3);
            let s1 = words[index - 2].rotate_right(17)
                ^ words[index - 2].rotate_right(19)
                ^ (words[index - 2] >> 10);
            words[index] = words[index - 16]
                .wrapping_add(s0)
                .wrapping_add(words[index - 7])
                .wrapping_add(s1);
        }
        let mut a = state[0];
        let mut b = state[1];
        let mut c = state[2];
        let mut d = state[3];
        let mut e = state[4];
        let mut f = state[5];
        let mut g = state[6];
        let mut h = state[7];
        for index in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = h
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[index])
                .wrapping_add(words[index]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);
            h = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }
        state[0] = state[0].wrapping_add(a);
        state[1] = state[1].wrapping_add(b);
        state[2] = state[2].wrapping_add(c);
        state[3] = state[3].wrapping_add(d);
        state[4] = state[4].wrapping_add(e);
        state[5] = state[5].wrapping_add(f);
        state[6] = state[6].wrapping_add(g);
        state[7] = state[7].wrapping_add(h);
    }
    let mut out = [0u8; 32];
    for (index, word) in state.iter().enumerate() {
        let bytes = word.to_be_bytes();
        out[index * 4] = bytes[0];
        out[index * 4 + 1] = bytes[1];
        out[index * 4 + 2] = bytes[2];
        out[index * 4 + 3] = bytes[3];
    }
    out
}

pub(crate) fn hex_encode(bytes: &[u8], upper: bool) -> String {
    let alphabet = if upper { HEX_UPPER } else { HEX_LOWER };
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(alphabet[(byte >> 4) as usize] as char);
        out.push(alphabet[(byte & 0x0f) as usize] as char);
    }
    out
}

fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

pub(crate) fn parse_color(input: &str) -> Result<Rgb, String> {
    let text = input.trim();
    if let Some(hex) = text.strip_prefix('#') {
        return parse_hex(hex);
    }
    let lower = text.to_ascii_lowercase();
    if let Some(inner) = lower
        .strip_prefix("rgb(")
        .and_then(|rest| rest.strip_suffix(')'))
    {
        let parts: Vec<&str> = inner.split(',').map(str::trim).collect();
        if parts.len() != 3 {
            return Err("rgb() needs 3 components".into());
        }
        return Ok(Rgb {
            r: parse_channel(parts[0])?,
            g: parse_channel(parts[1])?,
            b: parse_channel(parts[2])?,
        });
    }
    if text.chars().all(|ch| ch.is_ascii_hexdigit()) && (text.len() == 3 || text.len() == 6) {
        return parse_hex(text);
    }
    Err("expected #RRGGBB or rgb(r, g, b)".into())
}

fn parse_hex(input: &str) -> Result<Rgb, String> {
    let chars: Vec<char> = input.chars().collect();
    let hex: String = if chars.len() == 3 {
        chars.into_iter().flat_map(|ch| [ch, ch]).collect()
    } else if chars.len() == 6 {
        chars.into_iter().collect()
    } else {
        return Err("hex color must be #RGB or #RRGGBB".into());
    };
    if !hex.chars().all(|ch| ch.is_ascii_hexdigit()) {
        return Err("invalid hex digit".into());
    }
    Ok(Rgb {
        r: u8::from_str_radix(&hex[0..2], 16).map_err(|_| "invalid hex".to_string())?,
        g: u8::from_str_radix(&hex[2..4], 16).map_err(|_| "invalid hex".to_string())?,
        b: u8::from_str_radix(&hex[4..6], 16).map_err(|_| "invalid hex".to_string())?,
    })
}

fn parse_channel(input: &str) -> Result<u8, String> {
    if input.is_empty() || !input.chars().all(|ch| ch.is_ascii_digit()) {
        return Err(format!("invalid channel `{input}`"));
    }
    let value: u16 = input
        .parse()
        .map_err(|_| format!("invalid channel `{input}`"))?;
    if value > 255 {
        return Err(format!("channel {value} out of range"));
    }
    u8::try_from(value).map_err(|_| format!("channel {value} out of range"))
}

pub(crate) fn format_hex(color: Rgb) -> String {
    format!("#{:02X}{:02X}{:02X}", color.r, color.g, color.b)
}

pub(crate) fn format_rgb(color: Rgb) -> String {
    format!("rgb({}, {}, {})", color.r, color.g, color.b)
}

pub(crate) fn format_hsl(color: Rgb) -> String {
    let red = f64::from(color.r) / 255.0;
    let green = f64::from(color.g) / 255.0;
    let blue = f64::from(color.b) / 255.0;
    let max = red.max(green).max(blue);
    let min = red.min(green).min(blue);
    let lightness = (max + min) / 2.0;
    let (hue, saturation) = if max == min {
        (0.0, 0.0)
    } else {
        let delta = max - min;
        let saturation = if lightness > 0.5 {
            delta / (2.0 - max - min)
        } else {
            delta / (max + min)
        };
        let hue = if max == red {
            let mut value = (green - blue) / delta;
            if green < blue {
                value += 6.0;
            }
            value
        } else if max == green {
            (blue - red) / delta + 2.0
        } else {
            (red - green) / delta + 4.0
        };
        (hue / 6.0, saturation)
    };
    let mut degrees = (hue * 360.0).round() as i32;
    if degrees >= 360 {
        degrees -= 360;
    }
    if degrees < 0 {
        degrees += 360;
    }
    let sat = ((saturation * 100.0).round() as i32).clamp(0, 100);
    let light = ((lightness * 100.0).round() as i32).clamp(0, 100);
    format!("hsl({degrees}, {sat}%, {light}%)")
}

pub(crate) fn format_floats(color: Rgb) -> String {
    format!(
        "({:.3}, {:.3}, {:.3})",
        f64::from(color.r) / 255.0,
        f64::from(color.g) / 255.0,
        f64::from(color.b) / 255.0
    )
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

fn uuid_hits(bytes: Option<[u8; 16]>) -> Vec<DevHit> {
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

fn parse_epoch(raw: &str) -> Result<(i64, bool), String> {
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

fn civil_from_days(days: i64) -> Result<(i32, u32, u32), String> {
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

#[cfg(target_arch = "wasm32")]
mod guest {
    use std::time::{SystemTime, UNIX_EPOCH};

    use super::{DevHit, command_is_uuid, run_dev};

    wit_bindgen::generate!({
        path: "../../crates/spark-plugin-host/wit",
        world: "spark-plugin",
    });

    use draki::spark_plugin::host;
    use draki::spark_plugin::types::{ActionKind, ItemAction};

    struct DevtoolsPlugin;

    fn copy_action(text: &str) -> ItemAction {
        ItemAction {
            id: "copy".into(),
            label: "Copy".into(),
            shortcut_hint: "↩".into(),
            kind: ActionKind::CopyText,
            target: text.into(),
        }
    }

    fn to_item(hit: DevHit) -> ResultItem {
        ResultItem {
            id: hit.id,
            title: hit.title,
            subtitle: hit.subtitle,
            icon_key: "plugin".into(),
            badge: hit.badge,
            path: None,
            preview_text: hit.preview,
            autocomplete: hit.autocomplete,
            score: hit.score,
            primary_action: copy_action(&hit.copy_text),
            secondary_actions: Vec::new(),
        }
    }

    fn now_clock() -> (u64, u128) {
        match SystemTime::now().duration_since(UNIX_EPOCH) {
            Ok(duration) => (duration.as_secs(), duration.as_millis()),
            Err(_) => (0, 0),
        }
    }

    fn random_bytes() -> Result<[u8; 16], String> {
        let mut bytes = [0u8; 16];
        getrandom::fill(&mut bytes).map_err(|err| format!("randomness unavailable: {err}"))?;
        Ok(bytes)
    }

    impl Guest for DevtoolsPlugin {
        fn info() -> PluginInfo {
            PluginInfo {
                id: "devtools".into(),
                name: "Devtools".into(),
                version: env!("CARGO_PKG_VERSION").into(),
                description:
                    "Offline developer utilities for UUID, encoding, hashes, color, time, and JSON"
                        .into(),
                default_trigger: "dev".into(),
                icon_key: "plugin".into(),
                accent_hex: "#06B6D4".into(),
                placeholder: "uuid, b64, sha256, color, ts, json".into(),
            }
        }

        fn query(input: QueryInput) -> Result<Vec<ResultItem>, String> {
            if host::is_canceled() {
                return Ok(Vec::new());
            }
            let (now_secs, now_millis) = now_clock();
            let uuid_bytes = if command_is_uuid(&input.terms) {
                match random_bytes() {
                    Ok(bytes) => Some(bytes),
                    Err(err) => {
                        host::log("warn", &err);
                        None
                    }
                }
            } else {
                None
            };
            if host::is_canceled() {
                return Ok(Vec::new());
            }
            Ok(
                run_dev(&input.terms, now_secs, now_millis, uuid_bytes, input.limit)
                    .into_iter()
                    .map(to_item)
                    .collect(),
            )
        }

        fn execute(action_id: String, _payload: String) -> Result<ActionOutcome, String> {
            Err(format!("unsupported action `{action_id}`"))
        }
    }

    export!(DevtoolsPlugin);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn titles(terms: &str) -> Vec<String> {
        run_dev(terms, 1_700_000_000, 1_700_000_000_123, Some([0u8; 16]), 20)
            .into_iter()
            .map(|hit| hit.title)
            .collect()
    }

    #[test]
    fn help_lists_every_subcommand_with_autocomplete() {
        let hits = run_dev("", 0, 0, None, 20);
        assert_eq!(hits.len(), 9);
        assert_eq!(hits[0].id, "dev-help-uuid");
        assert_eq!(hits[0].title, "dev uuid");
        assert_eq!(hits[0].autocomplete.as_deref(), Some("dev uuid"));
        assert_eq!(hits[0].copy_text, "dev uuid");
        assert_eq!(hits[0].badge.as_deref(), Some("DEV"));
        assert_eq!(hits[0].score, 1_000);
        assert!(hits[0].preview.is_some());
        assert!(!hits[0].subtitle.is_empty());
        assert_eq!(hits[1].autocomplete.as_deref(), Some("dev b64 "));
        assert!(hits.iter().any(|hit| hit.title == "dev color #4285F4"));
        assert!(hits.iter().any(|hit| hit.title == "dev ts [epoch]"));
        assert!(hits.iter().any(|hit| hit.title == "dev json <raw>"));
    }

    #[test]
    fn prefix_filters_help() {
        let hits = run_dev("B6", 0, 0, None, 20);
        let names: Vec<_> = hits.iter().map(|hit| hit.title.as_str()).collect();
        assert_eq!(names, ["dev b64 <text>", "dev b64d <b64>"]);
        assert!(command_is_uuid("uuid"));
        assert!(command_is_uuid(" UUID "));
        assert!(!command_is_uuid("b64"));
    }

    #[test]
    fn uuid_v4_variants_are_standard() {
        let uuid = uuid_v4_from_bytes([0u8; 16]);
        assert_eq!(uuid.lower, "00000000-0000-4000-8000-000000000000");
        assert_eq!(uuid.upper, "00000000-0000-4000-8000-000000000000");
        assert_eq!(uuid.compact, "00000000000040008000000000000000");
        assert_eq!(&uuid.lower[14..15], "4");
        assert!(matches!(
            uuid.lower.as_bytes()[19],
            b'8' | b'9' | b'a' | b'b'
        ));
        let hits = run_dev("uuid", 0, 0, Some([0xFF; 16]), 10);
        assert_eq!(hits.len(), 3);
        assert!(hits[0].copy_text.starts_with("ffffffff-ffff-4fff-"));
        assert_eq!(hits[1].subtitle, "UUID v4 · uppercase");
        assert_eq!(hits[2].subtitle, "UUID v4 · compact");
        assert!(hits[2].copy_text.chars().all(|ch| ch != '-'));
        assert_eq!(hits[0].score, 1_000);
        assert!(hits[0].preview.is_some());
        let missing = &run_dev("uuid", 0, 0, None, 5)[0];
        assert_eq!(missing.badge.as_deref(), Some("ERR"));
        assert_eq!(missing.copy_text, missing.subtitle);
    }

    #[test]
    fn base64_roundtrip_and_vectors() {
        assert_eq!(b64_encode(b""), "");
        assert_eq!(b64_encode(b"f"), "Zg==");
        assert_eq!(b64_encode(b"fo"), "Zm8=");
        assert_eq!(b64_encode(b"foo"), "Zm9v");
        assert_eq!(b64_encode(b"hello"), "aGVsbG8=");
        assert_eq!(b64_decode("aGVs bG8=").unwrap(), b"hello");
        assert!(b64_decode("@@@@").is_err());
        assert_eq!(titles("b64 hello"), vec!["aGVsbG8="]);
        assert_eq!(titles("b64d aGVsbG8="), vec!["hello"]);
        let usage = &run_dev("b64", 0, 0, None, 5)[0];
        assert_eq!(usage.badge.as_deref(), Some("USAGE"));
        assert_eq!(usage.autocomplete.as_deref(), Some("dev b64 "));
        assert_eq!(usage.copy_text, "dev b64 <text>");
    }

    #[test]
    fn url_percent_coding() {
        assert_eq!(url_encode("a b/c"), "a%20b%2Fc");
        assert_eq!(url_encode("你好"), "%E4%BD%A0%E5%A5%BD");
        assert_eq!(url_encode("~._-"), "~._-");
        assert_eq!(url_decode("%2f%2F").unwrap(), "//");
        assert_eq!(url_decode("a+b").unwrap(), "a+b");
        assert!(url_decode("%zz").is_err());
        assert_eq!(titles("url a b"), vec!["a%20b"]);
        assert_eq!(titles("urld a%20b"), vec!["a b"]);
        let hit = &run_dev("url a b", 0, 0, None, 5)[0];
        assert_eq!(hit.preview.as_deref(), Some("a%20b"));
        assert_eq!(hit.badge.as_deref(), Some("URL"));
    }

    #[test]
    fn sha256_known_answers() {
        assert_eq!(
            hex_encode(&sha256(b""), false),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            hex_encode(&sha256(b"abc"), false),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            hex_encode(&sha256(b"hello"), false),
            "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824"
        );
        assert_eq!(
            hex_encode(&sha256(&[b'a'; 60]), false),
            "11ee391211c6256460b6ed375957fadd8061cafbb31daf967db875aebd5aaad4"
        );
        assert_eq!(
            hex_encode(&sha256("你好".as_bytes()), false),
            "670d9743542cae3ea7ebe36af56bd53648b0a1126162e78d81a32934a711302e"
        );
        let hits = run_dev("sha256 abc", 0, 0, None, 5);
        assert_eq!(
            hits[0].copy_text,
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(hits[1].copy_text, hits[0].copy_text.to_ascii_uppercase());
        assert_eq!(hits[1].badge.as_deref(), Some("SHA"));
        assert_eq!(hits[0].score, 1_000);
        assert_eq!(hits[1].score, 900);
    }

    #[test]
    fn color_conversions() {
        let google = parse_color("#4285F4").unwrap();
        assert_eq!((google.r, google.g, google.b), (66, 133, 244));
        assert_eq!(format_hex(google), "#4285F4");
        assert_eq!(format_rgb(google), "rgb(66, 133, 244)");
        assert_eq!(format_hsl(google), "hsl(217, 89%, 61%)");
        assert_eq!(format_floats(google), "(0.259, 0.522, 0.957)");
        assert_eq!(format_hex(parse_color("4285f4").unwrap()), "#4285F4");
        assert_eq!(
            format_rgb(parse_color("rgb(66, 133, 244)").unwrap()),
            "rgb(66, 133, 244)"
        );
        assert_eq!(format_hex(parse_color("#fff").unwrap()), "#FFFFFF");
        assert_eq!(
            format_hsl(parse_color("#FF0000").unwrap()),
            "hsl(0, 100%, 50%)"
        );
        assert_eq!(
            format_hsl(parse_color("#000000").unwrap()),
            "hsl(0, 0%, 0%)"
        );
        assert_eq!(
            format_hsl(parse_color("#FFFFFF").unwrap()),
            "hsl(0, 0%, 100%)"
        );
        let hits = run_dev("color #4285F4", 0, 0, None, 10);
        assert_eq!(hits.len(), 4);
        assert_eq!(hits[0].copy_text, "#4285F4");
        assert_eq!(hits[1].copy_text, "rgb(66, 133, 244)");
        assert_eq!(hits[2].copy_text, "hsl(217, 89%, 61%)");
        assert_eq!(hits[3].copy_text, "(0.259, 0.522, 0.957)");
        assert!(
            hits.iter()
                .all(|hit| hit.preview.is_some() && hit.badge.is_some())
        );
        assert_eq!(
            run_dev("color nope", 0, 0, None, 5)[0].badge.as_deref(),
            Some("ERR")
        );
    }

    #[test]
    fn timestamps_are_utc() {
        assert_eq!(format_unix_utc(0).unwrap(), "1970-01-01T00:00:00Z");
        assert_eq!(format_unix_utc(-1).unwrap(), "1969-12-31T23:59:59Z");
        assert_eq!(
            format_unix_utc(1_700_000_000).unwrap(),
            "2023-11-14T22:13:20Z"
        );
        assert_eq!(
            format_unix_utc(1_709_164_800).unwrap(),
            "2024-02-29T00:00:00Z"
        );
        assert_eq!(titles("ts 1700000000"), vec!["2023-11-14T22:13:20Z"]);
        assert_eq!(titles("ts 1700000000123"), vec!["2023-11-14T22:13:20Z"]);
        let now = run_dev("ts", 1_700_000_000, 1_700_000_000_123, None, 10);
        assert_eq!(now[0].copy_text, "1700000000");
        assert_eq!(now[1].copy_text, "1700000000123");
        assert_eq!(now[2].copy_text, "2023-11-14T22:13:20Z");
        assert_eq!(now[2].badge.as_deref(), Some("ISO"));
        assert_eq!(
            run_dev("ts nope", 0, 0, None, 5)[0].badge.as_deref(),
            Some("ERR")
        );
    }

    #[test]
    fn json_pretty_and_minified() {
        let hits = run_dev(r#"json {"b":1,"a":[2,3]}"#, 0, 0, None, 5);
        assert_eq!(hits.len(), 2);
        assert!(hits[0].copy_text.contains('\n'));
        assert_eq!(hits[1].copy_text, r#"{"b":1,"a":[2,3]}"#);
        let parsed: serde_json::Value = serde_json::from_str(&hits[0].copy_text).unwrap();
        assert_eq!(parsed["b"], 1);
        assert_eq!(hits[0].title, "Pretty JSON");
        assert_eq!(hits[1].title, "Minified JSON");
        assert!(
            hits[0]
                .preview
                .as_ref()
                .is_some_and(|text| text.contains('\n'))
        );
        assert_eq!(run_dev("json {", 0, 0, None, 5)[0].title, "Invalid JSON");
        assert_eq!(
            run_dev("json 你好", 0, 0, None, 5)[0].badge.as_deref(),
            Some("ERR")
        );
    }

    #[test]
    fn unknown_command_does_not_panic() {
        let hit = &run_dev("nope now", 0, 0, None, 5)[0];
        assert!(hit.title.contains("Unknown"));
        assert_eq!(hit.copy_text, hit.subtitle);
        assert!(hit.id.starts_with("dev-error"));
        assert_eq!(hit.score, 1);
        assert!(hit.autocomplete.is_none());
    }
}
