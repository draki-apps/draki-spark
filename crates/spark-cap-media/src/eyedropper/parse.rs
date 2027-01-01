//! Parses eyedropper stdout and GDBus `PickColor` GVariant payloads without launching a picker.
#![cfg_attr(not(any(target_os = "linux", test)), allow(dead_code))]

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum PortalColorOutcome {
    Picked(String),
    Cancelled,
    Unavailable,
    Malformed,
}

/// Parses GDBus `org.freedesktop.portal.Screenshot.PickColor` GVariant output into `#RRGGBB`.
///
/// Accepts:
/// - `Request::Response` tuples: `(uint32 0, {'color': <(r, g, b)>})`, `(uint32 1, @a{sv} {})`
/// - Direct GDBus dict replies: `({'color': <(r, g, b)>},)`
/// - Bare GVariant RGB float tuples: `(r, g, b)` with values in `0.0..=1.0` (clamped if out of range)
pub(crate) fn parse_gdbus_pick_color(text: &str) -> PortalColorOutcome {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return PortalColorOutcome::Malformed;
    }

    if let Some(inner) = trimmed.strip_prefix('(').and_then(|s| s.strip_suffix(')'))
        && let Some((head, rest)) = inner.split_once(',')
        && rest.contains('{')
    {
        let head = head.trim();
        let code_text = head.strip_prefix("uint32").map(str::trim).unwrap_or(head);
        if let Ok(code) = code_text.parse::<u32>() {
            return match code {
                0 => parse_color_dict_entry(rest).unwrap_or(PortalColorOutcome::Malformed),
                1 => PortalColorOutcome::Cancelled,
                2 => PortalColorOutcome::Unavailable,
                _ => PortalColorOutcome::Malformed,
            };
        }
    }

    if trimmed.contains("'color'") || trimmed.contains("\"color\"") {
        return parse_color_dict_entry(trimmed).unwrap_or(PortalColorOutcome::Malformed);
    }

    parse_rgb_float_tuple(trimmed)
        .map(PortalColorOutcome::Picked)
        .unwrap_or(PortalColorOutcome::Malformed)
}

fn parse_color_dict_entry(text: &str) -> Option<PortalColorOutcome> {
    let after_key = if let Some(idx) = text.find("'color'") {
        &text[idx + "'color'".len()..]
    } else {
        let idx = text.find("\"color\"")?;
        &text[idx + "\"color\"".len()..]
    };
    let after_colon = after_key.trim_start().strip_prefix(':')?.trim_start();
    let after_variant = after_colon
        .strip_prefix('<')
        .unwrap_or(after_colon)
        .trim_start();
    if !after_variant.starts_with('(') {
        return None;
    }
    let close = after_variant.find(')')?;
    let tuple = &after_variant[..=close];
    parse_rgb_float_tuple(tuple).map(PortalColorOutcome::Picked)
}

fn parse_rgb_float_tuple(text: &str) -> Option<String> {
    let mut current = text.trim();
    if !current.starts_with('(') || !current.ends_with(')') {
        return None;
    }
    current = current[1..current.len() - 1].trim();
    current = current.strip_suffix(',').unwrap_or(current).trim();
    if let Some(unwrapped) = current.strip_prefix('<').and_then(|s| s.strip_suffix('>')) {
        let inner = unwrapped.trim();
        if !inner.starts_with('(') || !inner.ends_with(')') {
            return None;
        }
        current = inner[1..inner.len() - 1].trim();
    }
    if current.contains(['(', ')', '{', '}']) {
        return None;
    }
    let parts: Vec<&str> = current.split(',').collect();
    if parts.len() != 3 {
        return None;
    }
    let red = parse_gvariant_double(parts[0])?;
    let green = parse_gvariant_double(parts[1])?;
    let blue = parse_gvariant_double(parts[2])?;
    Some(super::srgb_components_to_hex(red, green, blue))
}

fn parse_gvariant_double(token: &str) -> Option<f64> {
    let trimmed = token.trim();
    let numeric = trimmed
        .strip_prefix("double")
        .map(str::trim)
        .unwrap_or(trimmed);
    if numeric.is_empty() {
        return None;
    }
    let value: f64 = numeric.parse().ok()?;
    if !value.is_finite() {
        return None;
    }
    Some(value)
}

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
