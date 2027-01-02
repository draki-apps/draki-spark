use super::PreviewItem;
use super::contrast::contrast_ratio;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Rgb {
    pub(super) r: u8,
    pub(super) g: u8,
    pub(super) b: u8,
}

pub(super) fn parse_color(input: &str, allow_bare_hex: bool) -> Option<Rgb> {
    let s = input.trim().to_ascii_lowercase();
    if let Some(hex) = s.strip_prefix('#').or_else(|| s.strip_prefix("0x")) {
        return parse_hex_rgb(hex);
    }
    if let Some(rgb) = named_color(&s) {
        return Some(rgb);
    }
    if let Some(inner) = s.strip_prefix("rgb(").and_then(|v| v.strip_suffix(')')) {
        let nums: Vec<u8> = inner
            .split([',', ' '])
            .filter(|part| !part.is_empty())
            .map(|part| part.parse::<u8>().ok())
            .collect::<Option<Vec<_>>>()?;
        if nums.len() == 3 {
            return Some(Rgb {
                r: nums[0],
                g: nums[1],
                b: nums[2],
            });
        }
    }
    if let Some(inner) = s.strip_prefix("hsl(").and_then(|v| v.strip_suffix(')')) {
        return parse_hsl_rgb(inner);
    }
    if allow_bare_hex {
        return parse_hex_rgb(&s);
    }
    None
}

pub(super) fn parse_hex_rgb(hex: &str) -> Option<Rgb> {
    if !hex.is_ascii() {
        return None;
    }
    match hex.len() {
        3 => {
            let r = u8::from_str_radix(hex.get(0..1)?, 16).ok()? * 17;
            let g = u8::from_str_radix(hex.get(1..2)?, 16).ok()? * 17;
            let b = u8::from_str_radix(hex.get(2..3)?, 16).ok()? * 17;
            Some(Rgb { r, g, b })
        }
        6 => {
            let r = u8::from_str_radix(hex.get(0..2)?, 16).ok()?;
            let g = u8::from_str_radix(hex.get(2..4)?, 16).ok()?;
            let b = u8::from_str_radix(hex.get(4..6)?, 16).ok()?;
            Some(Rgb { r, g, b })
        }
        _ => None,
    }
}

fn parse_hsl_rgb(inner: &str) -> Option<Rgb> {
    let parts: Vec<&str> = inner
        .split([',', ' '])
        .filter(|part| !part.is_empty())
        .collect();
    if parts.len() != 3 {
        return None;
    }
    let h_raw = parts[0].strip_suffix("deg").unwrap_or(parts[0]);
    let h = h_raw.parse::<f64>().ok()?.rem_euclid(360.0);
    let s = parts[1].strip_suffix('%')?.parse::<f64>().ok()?;
    let l = parts[2].strip_suffix('%')?.parse::<f64>().ok()?;
    if !h.is_finite() || !(0.0..=100.0).contains(&s) || !(0.0..=100.0).contains(&l) {
        return None;
    }
    let s = s / 100.0;
    let l = l / 100.0;
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let x = c * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
    let m = l - c / 2.0;
    let (r1, g1, b1) = match h as u16 {
        0..=59 => (c, x, 0.0),
        60..=119 => (x, c, 0.0),
        120..=179 => (0.0, c, x),
        180..=239 => (0.0, x, c),
        240..=299 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    Some(Rgb {
        r: ((r1 + m) * 255.0).round().clamp(0.0, 255.0) as u8,
        g: ((g1 + m) * 255.0).round().clamp(0.0, 255.0) as u8,
        b: ((b1 + m) * 255.0).round().clamp(0.0, 255.0) as u8,
    })
}

pub(super) fn named_color(name: &str) -> Option<Rgb> {
    let (r, g, b) = match name {
        "white" => (255, 255, 255),
        "black" => (0, 0, 0),
        "slate" => (30, 41, 59),
        "gray" | "grey" => (128, 128, 128),
        "red" => (239, 68, 68),
        "blue" => (43, 140, 255),
        "green" => (34, 197, 94),
        "emerald" => (16, 185, 129),
        "indigo" => (99, 102, 241),
        "purple" => (168, 85, 247),
        "coral" => (255, 127, 80),
        "amber" => (245, 158, 11),
        "cyan" => (6, 182, 212),
        "pink" => (236, 72, 153),
        _ => return None,
    };
    Some(Rgb { r, g, b })
}

pub(super) fn color_items(c: &Rgb, base_score: i64) -> Vec<PreviewItem> {
    let hex = format!("#{:02X}{:02X}{:02X}", c.r, c.g, c.b);
    let rgb = format!("rgb({}, {}, {})", c.r, c.g, c.b);
    let (h, s, l) = rgb_to_hsl(*c);
    let hsl = format!("hsl({h:.0}, {s:.0}%, {l:.0}%)");
    let (ok_l, ok_c, ok_h) = rgb_to_oklch(*c);
    let oklch = format!("oklch({ok_l:.3} {ok_c:.3} {ok_h:.1})");
    let vs_white = contrast_ratio(
        *c,
        Rgb {
            r: 255,
            g: 255,
            b: 255,
        },
    );
    let vs_dark = contrast_ratio(*c, Rgb { r: 9, g: 11, b: 16 });
    let preview = format!(
        "Swatch: {hex}\n\nHEX:   {hex}\nRGB:   {rgb}\nHSL:   {hsl}\nOKLCH: {oklch}\n\nWCAG Contrast:\n  vs #FFFFFF: {vs_white:.2}:1\n  vs #090B10: {vs_dark:.2}:1\n  Tip: Try `{hex} vs #ffffff`"
    );
    [
        ("HEX", hex.clone()),
        ("RGB", rgb),
        ("HSL", hsl),
        ("OKLCH", oklch),
    ]
    .into_iter()
    .enumerate()
    .map(|(idx, (fmt, val))| PreviewItem {
        id: format!("color:{fmt}"),
        title: val.clone(),
        subtitle: format!("{fmt} · Press Enter to copy"),
        badge: hex.clone(),
        icon_key: "palette".to_string(),
        swatch_hex: hex.clone(),
        primary_action: "copy".to_string(),
        payload: val.clone(),
        copy_text: val,
        preview_title: format!("Color {hex}"),
        preview_subtitle: "HEX · RGB · HSL · OKLCH · WCAG".to_string(),
        preview_body: preview.clone(),
        preview_path: String::new(),
        control_kind: String::new(),
        control_key: String::new(),
        control_on: false,
        control_value: String::new(),
        choice_a: String::new(),
        choice_b: String::new(),
        choice_c: String::new(),
        score: base_score - (idx as i64 * 10),
    })
    .collect()
}

pub(super) fn rgb_to_hsl(c: Rgb) -> (f64, f64, f64) {
    let r = f64::from(c.r) / 255.0;
    let g = f64::from(c.g) / 255.0;
    let b = f64::from(c.b) / 255.0;
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) / 2.0;
    if (max - min).abs() < f64::EPSILON {
        return (0.0, 0.0, l * 100.0);
    }
    let d = max - min;
    let s = if l > 0.5 {
        d / (2.0 - max - min)
    } else {
        d / (max + min)
    };
    let mut h = if (max - r).abs() < f64::EPSILON {
        (g - b) / d + if g < b { 6.0 } else { 0.0 }
    } else if (max - g).abs() < f64::EPSILON {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    h *= 60.0;
    (h, s * 100.0, l * 100.0)
}

pub(super) fn srgb_channel_linear(ch: u8) -> f64 {
    let v = f64::from(ch) / 255.0;
    if v <= 0.04045 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

pub(super) fn rgb_to_oklch(c: Rgb) -> (f64, f64, f64) {
    let r = srgb_channel_linear(c.r);
    let g = srgb_channel_linear(c.g);
    let b = srgb_channel_linear(c.b);
    let l = (0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b).cbrt();
    let m = (0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b).cbrt();
    let s = (0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b).cbrt();
    let ok_l = 0.2104542553 * l + 0.7936177850 * m - 0.0040720468 * s;
    let ok_a = 1.9779984951 * l - 2.4285922050 * m + 0.4505937099 * s;
    let ok_b = 0.0259040371 * l + 0.7827717662 * m - 0.8086757660 * s;
    let chroma = (ok_a * ok_a + ok_b * ok_b).sqrt();
    let mut hue = ok_b.atan2(ok_a).to_degrees();
    if hue < 0.0 {
        hue += 360.0;
    }
    (ok_l.clamp(0.0, 1.0), chroma, hue)
}
