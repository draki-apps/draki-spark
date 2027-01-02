//! Color parsers for hex, RGB, HSL, and OKLCH.

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rgba {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
    pub alpha: f64,
}

pub fn from_bytes(r: u8, g: u8, b: u8, a: u8) -> Rgba {
    Rgba {
        r,
        g,
        b,
        a,
        alpha: if a == 255 { 1.0 } else { f64::from(a) / 255.0 },
    }
}

pub fn from_alpha(r: u8, g: u8, b: u8, alpha: f64) -> Rgba {
    let alpha = alpha.clamp(0.0, 1.0);
    let a = (alpha * 255.0).round() as u8;
    Rgba {
        r,
        g,
        b,
        a,
        alpha: if a == 255 { 1.0 } else { alpha },
    }
}

pub fn parse_color_with_mode(
    input: &str,
    allow_bare_hex: bool,
    named: impl Fn(&str) -> Option<Rgba>,
) -> Option<Rgba> {
    let text = input.trim();
    if text.is_empty() || text.chars().any(|ch| ch.is_control()) {
        return None;
    }
    if let Some(digits) = text.strip_prefix('#') {
        return parse_hex_digits(digits);
    }
    if let Some(digits) = text.strip_prefix("0x").or_else(|| text.strip_prefix("0X")) {
        return parse_hex_digits(digits);
    }
    if let Some(color) = named(text) {
        return Some(color);
    }
    if allow_bare_hex && is_bare_hex(text) {
        return parse_hex_digits(text);
    }
    parse_function(text)
}

fn is_bare_hex(text: &str) -> bool {
    matches!(text.len(), 3 | 4 | 6 | 8) && text.chars().all(|ch| ch.is_ascii_hexdigit())
}

pub fn parse_hex_digits(digits: &str) -> Option<Rgba> {
    if digits.is_empty() || !digits.chars().all(|ch| ch.is_ascii_hexdigit()) {
        return None;
    }
    let expanded = match digits.len() {
        3 | 4 => digits
            .chars()
            .map(|ch| format!("{ch}{ch}"))
            .collect::<String>(),
        6 | 8 => digits.to_owned(),
        _ => return None,
    };
    let r = u8::from_str_radix(&expanded[0..2], 16).ok()?;
    let g = u8::from_str_radix(&expanded[2..4], 16).ok()?;
    let b = u8::from_str_radix(&expanded[4..6], 16).ok()?;
    if expanded.len() == 8 {
        let a = u8::from_str_radix(&expanded[6..8], 16).ok()?;
        Some(from_bytes(r, g, b, a))
    } else {
        Some(from_bytes(r, g, b, 255))
    }
}

fn parse_function(text: &str) -> Option<Rgba> {
    let open = text.find('(')?;
    if !text.ends_with(')') || text.matches('(').count() != 1 || text.matches(')').count() != 1 {
        return None;
    }
    let name = text[..open].trim().to_ascii_lowercase();
    if name.is_empty() || !name.chars().all(|ch| ch.is_ascii_alphabetic()) {
        return None;
    }
    let body = text[open + 1..text.len() - 1].trim();
    if body.is_empty() || body.contains(['(', ')']) {
        return None;
    }
    match name.as_str() {
        "rgb" | "rgba" => parse_rgb_body(body),
        "hsl" | "hsla" => super::convert::parse_hsl_body(body),
        "oklch" => super::convert::parse_oklch_body(body),
        _ => None,
    }
}

pub fn split_alpha(body: &str) -> Option<(&str, Option<&str>)> {
    let mut parts = body.split('/');
    let main = parts.next()?.trim();
    let alpha = parts.next().map(str::trim);
    if parts.next().is_some() || main.is_empty() {
        return None;
    }
    if let Some(alpha) = alpha
        && (alpha.is_empty() || main.contains(','))
    {
        return None;
    }
    Some((main, alpha))
}

fn components(main: &str) -> Option<Vec<&str>> {
    if main.contains(',') {
        let parts: Vec<&str> = main.split(',').map(str::trim).collect();
        if parts.iter().any(|part| part.is_empty()) {
            return None;
        }
        Some(parts)
    } else {
        let parts: Vec<&str> = main.split_whitespace().collect();
        (!parts.is_empty()).then_some(parts)
    }
}

fn parse_rgb_body(body: &str) -> Option<Rgba> {
    let (main, alpha) = split_alpha(body)?;
    let parts = components(main)?;
    let (channels, inline_alpha) = match parts.len() {
        3 => (parts, None),
        4 => {
            let alpha = parts[3];
            (parts[..3].to_vec(), Some(alpha))
        }
        _ => return None,
    };
    if alpha.is_some() && inline_alpha.is_some() {
        return None;
    }
    let r = parse_rgb_channel(channels[0])?;
    let g = parse_rgb_channel(channels[1])?;
    let b = parse_rgb_channel(channels[2])?;
    let alpha = match alpha.or(inline_alpha) {
        Some(text) => parse_alpha(text)?,
        None => 1.0,
    };
    Some(from_alpha(r, g, b, alpha))
}

fn parse_rgb_channel(text: &str) -> Option<u8> {
    let trimmed = text.trim();
    if trimmed.eq_ignore_ascii_case("none") {
        return Some(0);
    }
    if let Some(percent) = trimmed.strip_suffix('%') {
        let value = parse_number(percent)?;
        if value < 0.0 || value > 100.0 {
            return None;
        }
        return Some((value / 100.0 * 255.0).round().clamp(0.0, 255.0) as u8);
    }
    let value = parse_number(trimmed)?;
    if (0.0..=255.0).contains(&value) {
        Some(value.round().clamp(0.0, 255.0) as u8)
    } else {
        None
    }
}

pub fn parse_alpha(text: &str) -> Option<f64> {
    let trimmed = text.trim();
    if trimmed.eq_ignore_ascii_case("none") {
        return Some(0.0);
    }
    if let Some(percent) = trimmed.strip_suffix('%') {
        let value = parse_number(percent)?;
        return (0.0..=100.0).contains(&value).then_some(value / 100.0);
    }
    let value = parse_number(trimmed)?;
    (0.0..=1.0).contains(&value).then_some(value)
}

pub fn parse_number(text: &str) -> Option<f64> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    let mut chars = text.chars();
    let first = chars.next()?;
    let rest = if first == '+' || first == '-' {
        chars.as_str()
    } else {
        text
    };
    if rest.is_empty() {
        return None;
    }
    let mut seen_dot = false;
    let mut seen_digit = false;
    for ch in rest.chars() {
        if ch.is_ascii_digit() {
            seen_digit = true;
        } else if ch == '.' && !seen_dot {
            seen_dot = true;
        } else {
            return None;
        }
    }
    if !seen_digit {
        return None;
    }
    let value: f64 = text.parse().ok()?;
    value.is_finite().then_some(value)
}

#[cfg(test)]
pub fn normalize_hex(text: &str) -> Option<String> {
    let trimmed = text.trim().trim_matches('"').trim();
    let digits = trimmed
        .strip_prefix('#')
        .unwrap_or(trimmed)
        .strip_prefix("0x")
        .or_else(|| {
            trimmed
                .strip_prefix('#')
                .unwrap_or(trimmed)
                .strip_prefix("0X")
        })
        .unwrap_or(trimmed.strip_prefix('#').unwrap_or(trimmed));
    let color = parse_hex_digits(digits)?;
    Some(format!("#{:02X}{:02X}{:02X}", color.r, color.g, color.b))
}
