//! HSL and OKLCH conversion.

use super::parse::{Rgba, from_alpha, parse_alpha, parse_number, split_alpha};

pub fn opaque_hex(color: &Rgba) -> String {
    format!("#{:02X}{:02X}{:02X}", color.r, color.g, color.b)
}

pub fn format_hex(color: &Rgba) -> String {
    if color.a == 255 {
        opaque_hex(color)
    } else {
        format!(
            "#{0:02X}{1:02X}{2:02X}{3:02X}",
            color.r, color.g, color.b, color.a
        )
    }
}

fn format_alpha(alpha: f64) -> String {
    let rounded = (alpha * 1000.0).round() / 1000.0;
    let mut text = format!("{rounded:.3}");
    while text.contains('.') && text.ends_with('0') {
        text.pop();
    }
    if text.ends_with('.') {
        text.pop();
    }
    text
}

pub fn format_rgb(color: &Rgba) -> String {
    if color.a == 255 {
        format!("rgb({}, {}, {})", color.r, color.g, color.b)
    } else {
        format!(
            "rgba({}, {}, {}, {})",
            color.r,
            color.g,
            color.b,
            format_alpha(color.alpha)
        )
    }
}

pub fn format_hsl(color: &Rgba) -> String {
    let (hue, saturation, lightness) = hsl_components(color);
    let hue = (hue.round() as i32).rem_euclid(360);
    let saturation = (saturation * 100.0).round().clamp(0.0, 100.0) as i32;
    let lightness = (lightness * 100.0).round().clamp(0.0, 100.0) as i32;
    if color.a == 255 {
        format!("hsl({hue}, {saturation}%, {lightness}%)")
    } else {
        format!(
            "hsla({hue}, {saturation}%, {lightness}%, {})",
            format_alpha(color.alpha)
        )
    }
}

pub fn format_oklch(color: &Rgba) -> String {
    let (lightness, chroma, hue) = oklch_components(color);
    if color.a == 255 {
        format!("oklch({lightness:.4} {chroma:.4} {hue:.2})")
    } else {
        format!(
            "oklch({lightness:.4} {chroma:.4} {hue:.2} / {})",
            format_alpha(color.alpha)
        )
    }
}

pub fn parse_hsl_body(body: &str) -> Option<Rgba> {
    let (main, alpha) = split_alpha(body)?;
    let parts = split_parts(main)?;
    let valid_arity = parts.len() == 3 || (parts.len() == 4 && alpha.is_none());
    if !valid_arity {
        return None;
    }
    let hue = parse_hue(parts[0])?;
    let saturation = parse_percent(parts[1])?;
    let lightness = parse_percent(parts[2])?;
    let alpha = match alpha.or(parts.get(3).copied()) {
        Some(text) => parse_alpha(text)?,
        None => 1.0,
    };
    Some(hsl_to_rgba(hue, saturation, lightness, alpha))
}

pub fn parse_oklch_body(body: &str) -> Option<Rgba> {
    let (main, alpha) = split_alpha(body)?;
    let parts = split_parts(main)?;
    let valid_arity = parts.len() == 3 || (parts.len() == 4 && alpha.is_none());
    if !valid_arity {
        return None;
    }
    let lightness = parse_oklch_lightness(parts[0])?;
    let chroma = parse_chroma(parts[1])?;
    let hue = parse_hue(parts[2])?;
    let alpha = match alpha.or(parts.get(3).copied()) {
        Some(text) => parse_alpha(text)?,
        None => 1.0,
    };
    Some(oklch_to_rgba(lightness, chroma, hue, alpha))
}

fn split_parts(main: &str) -> Option<Vec<&str>> {
    let parts: Vec<&str> = if main.contains(',') {
        main.split(',').map(str::trim).collect()
    } else {
        main.split_whitespace().collect()
    };
    if parts.iter().any(|part| part.is_empty()) {
        None
    } else {
        Some(parts)
    }
}

fn parse_percent(text: &str) -> Option<f64> {
    let trimmed = text.trim();
    if trimmed.eq_ignore_ascii_case("none") {
        return Some(0.0);
    }
    let raw = trimmed.strip_suffix('%').unwrap_or(trimmed);
    let value = parse_number(raw)?;
    (0.0..=100.0).contains(&value).then_some(value / 100.0)
}

fn parse_oklch_lightness(text: &str) -> Option<f64> {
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

fn parse_chroma(text: &str) -> Option<f64> {
    let trimmed = text.trim();
    if trimmed.eq_ignore_ascii_case("none") {
        return Some(0.0);
    }
    if let Some(percent) = trimmed.strip_suffix('%') {
        let value = parse_number(percent)?;
        return (0.0..=250.0)
            .contains(&value)
            .then_some(value * 0.4 / 100.0);
    }
    let value = parse_number(trimmed)?;
    (0.0..=1.0).contains(&value).then_some(value)
}

fn parse_hue(text: &str) -> Option<f64> {
    let trimmed = text.trim();
    if trimmed.eq_ignore_ascii_case("none") {
        return Some(0.0);
    }
    let lower = trimmed.to_ascii_lowercase();
    let (raw, scale) = if let Some(stripped) = lower.strip_suffix("grad") {
        (&trimmed[..stripped.len()], 0.9)
    } else if let Some(stripped) = lower.strip_suffix("turn") {
        (&trimmed[..stripped.len()], 360.0)
    } else if let Some(stripped) = lower.strip_suffix("deg") {
        (&trimmed[..stripped.len()], 1.0)
    } else if let Some(stripped) = lower.strip_suffix("rad") {
        (&trimmed[..stripped.len()], 180.0 / std::f64::consts::PI)
    } else {
        (trimmed, 1.0)
    };
    let value = parse_number(raw)?;
    Some((value * scale).rem_euclid(360.0))
}

pub(super) fn channel_unit(channel: u8) -> f64 {
    f64::from(channel) / 255.0
}

fn srgb_u8(channel: f64) -> u8 {
    (channel.clamp(0.0, 1.0) * 255.0).round() as u8
}

pub(super) fn srgb_to_linear(channel: f64) -> f64 {
    if channel <= 0.04045 {
        channel / 12.92
    } else {
        ((channel + 0.055) / 1.055).powf(2.4)
    }
}

fn linear_to_srgb(channel: f64) -> f64 {
    let encoded = if channel <= 0.0031308 {
        12.92 * channel
    } else {
        1.055 * channel.powf(1.0 / 2.4) - 0.055
    };
    encoded.clamp(0.0, 1.0)
}

fn unit_to_u8(channel: f64) -> u8 {
    (linear_to_srgb(channel) * 255.0).round() as u8
}

fn hsl_components(color: &Rgba) -> (f64, f64, f64) {
    let red = channel_unit(color.r);
    let green = channel_unit(color.g);
    let blue = channel_unit(color.b);
    let max = red.max(green).max(blue);
    let min = red.min(green).min(blue);
    let lightness = (max + min) / 2.0;
    let delta = max - min;
    if delta < 1.0e-12 {
        return (0.0, 0.0, lightness);
    }
    let saturation = if lightness > 0.5 {
        delta / (2.0 - max - min)
    } else {
        delta / (max + min)
    };
    let hue = if (max - red).abs() < 1.0e-12 {
        let mut value = (green - blue) / delta;
        if green < blue {
            value += 6.0;
        }
        value
    } else if (max - green).abs() < 1.0e-12 {
        (blue - red) / delta + 2.0
    } else {
        (red - green) / delta + 4.0
    };
    (hue * 60.0, saturation, lightness)
}

fn hsl_to_rgba(hue: f64, saturation: f64, lightness: f64, alpha: f64) -> Rgba {
    let hue = hue.rem_euclid(360.0) / 360.0;
    let saturation = saturation.clamp(0.0, 1.0);
    let lightness = lightness.clamp(0.0, 1.0);
    if saturation <= 1.0e-12 {
        let channel = srgb_u8(lightness);
        return from_alpha(channel, channel, channel, alpha);
    }
    let queue = if lightness < 0.5 {
        lightness * (1.0 + saturation)
    } else {
        lightness + saturation - lightness * saturation
    };
    let pivot = 2.0 * lightness - queue;
    from_alpha(
        srgb_u8(hue_channel(pivot, queue, hue + 1.0 / 3.0)),
        srgb_u8(hue_channel(pivot, queue, hue)),
        srgb_u8(hue_channel(pivot, queue, hue - 1.0 / 3.0)),
        alpha,
    )
}

fn hue_channel(pivot: f64, queue: f64, mut hue: f64) -> f64 {
    if hue < 0.0 {
        hue += 1.0;
    }
    if hue > 1.0 {
        hue -= 1.0;
    }
    if hue < 1.0 / 6.0 {
        pivot + (queue - pivot) * 6.0 * hue
    } else if hue < 0.5 {
        queue
    } else if hue < 2.0 / 3.0 {
        pivot + (queue - pivot) * (2.0 / 3.0 - hue) * 6.0
    } else {
        pivot
    }
}

fn rgb_to_oklab(color: &Rgba) -> (f64, f64, f64) {
    let red = srgb_to_linear(channel_unit(color.r));
    let green = srgb_to_linear(channel_unit(color.g));
    let blue = srgb_to_linear(channel_unit(color.b));
    let l = 0.412_221_470_8 * red + 0.536_332_536_3 * green + 0.051_445_992_9 * blue;
    let m = 0.211_903_498_2 * red + 0.680_699_545_1 * green + 0.107_396_956_6 * blue;
    let s = 0.088_302_461_9 * red + 0.281_718_837_6 * green + 0.629_978_700_5 * blue;
    let l = l.cbrt();
    let m = m.cbrt();
    let s = s.cbrt();
    (
        0.210_454_255_3 * l + 0.793_617_785_0 * m - 0.004_072_046_8 * s,
        1.977_998_495_1 * l - 2.428_592_205_0 * m + 0.450_593_709_9 * s,
        0.025_904_037_1 * l + 0.782_771_766_2 * m - 0.808_675_766_0 * s,
    )
}

fn oklab_to_linear(lightness: f64, a: f64, b: f64) -> (f64, f64, f64) {
    let l = lightness + 0.396_337_777_4 * a + 0.215_803_757_3 * b;
    let m = lightness - 0.105_561_345_8 * a - 0.063_854_172_8 * b;
    let s = lightness - 0.089_484_177_5 * a - 1.291_485_548_0 * b;
    let l = l.powi(3);
    let m = m.powi(3);
    let s = s.powi(3);
    (
        4.076_741_662_1 * l - 3.307_711_591_3 * m + 0.230_969_929_2 * s,
        -1.268_438_004_6 * l + 2.609_757_401_1 * m - 0.341_319_396_5 * s,
        -0.004_196_086_3 * l - 0.703_418_614_7 * m + 1.707_614_701_0 * s,
    )
}

fn oklch_components(color: &Rgba) -> (f64, f64, f64) {
    let (lightness, a, b) = rgb_to_oklab(color);
    let chroma = a.hypot(b).max(0.0);
    let hue = if chroma < 1.0e-6 {
        0.0
    } else {
        let hue = b.atan2(a).to_degrees();
        if hue < 0.0 { hue + 360.0 } else { hue }
    };
    (lightness.clamp(0.0, 1.0), chroma, hue)
}

fn oklch_to_rgba(lightness: f64, chroma: f64, hue: f64, alpha: f64) -> Rgba {
    let radians = hue.to_radians();
    let (red, green, blue) =
        oklab_to_linear(lightness, chroma * radians.cos(), chroma * radians.sin());
    from_alpha(unit_to_u8(red), unit_to_u8(green), unit_to_u8(blue), alpha)
}
