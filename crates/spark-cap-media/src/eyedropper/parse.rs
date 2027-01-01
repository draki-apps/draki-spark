//! Parses eyedropper stdout without launching a picker.
#![cfg_attr(not(target_os = "linux"), allow(dead_code))]

pub(crate) fn parse_picker_output(text: &str) -> Option<String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return None;
    }
    parse_picker_token(trimmed).or_else(|| {
        trimmed
            .lines()
            .find_map(|line| parse_picker_token(line.trim()))
    })
}

fn parse_picker_token(text: &str) -> Option<String> {
    let text = text.trim().trim_matches('"').trim();
    if text.is_empty() {
        return None;
    }
    parse_hex_token(text).or_else(|| parse_rgb_token(text))
}

fn parse_hex_token(text: &str) -> Option<String> {
    let digits = text.strip_prefix('#').unwrap_or(text);
    let digits = digits
        .strip_prefix("0x")
        .or_else(|| digits.strip_prefix("0X"))
        .unwrap_or(digits);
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
    Some(format!("#{}", expanded[..6].to_ascii_uppercase()))
}

fn parse_rgb_token(text: &str) -> Option<String> {
    let open = text.find('(')?;
    if !text.ends_with(')') || text[open + 1..text.len() - 1].contains(['(', ')']) {
        return None;
    }
    let name = text[..open].trim().to_ascii_lowercase();
    if name != "rgb" && name != "rgba" {
        return None;
    }
    let body = text[open + 1..text.len() - 1].trim();
    let body = body.split('/').next()?.trim();
    if body.is_empty() {
        return None;
    }
    let channels: Vec<&str> = if body.contains(',') {
        body.split(',')
            .map(str::trim)
            .filter(|part| !part.is_empty())
            .collect()
    } else {
        body.split_whitespace().collect()
    };
    if channels.len() < 3 {
        return None;
    }
    let red = parse_channel(channels[0])?;
    let green = parse_channel(channels[1])?;
    let blue = parse_channel(channels[2])?;
    Some(format!("#{red:02X}{green:02X}{blue:02X}"))
}

fn parse_channel(text: &str) -> Option<u8> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    if let Some(percent) = text.strip_suffix('%') {
        let value: f64 = percent.trim().parse().ok()?;
        if !value.is_finite() || !(0.0..=100.0).contains(&value) {
            return None;
        }
        return Some((value / 100.0 * 255.0).round().clamp(0.0, 255.0) as u8);
    }
    let value: f64 = text.parse().ok()?;
    if !value.is_finite() {
        return None;
    }
    if text.contains('.') && (0.0..=1.0).contains(&value) {
        return Some((value * 255.0).round().clamp(0.0, 255.0) as u8);
    }
    if (0.0..=255.0).contains(&value) {
        Some(value.round().clamp(0.0, 255.0) as u8)
    } else {
        None
    }
}
