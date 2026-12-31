//! Parse colors and convert HEX, RGB, HSL, and OKLCH.

use spark_core::{ItemAction, ItemKind, PluginActionOutcome, QueryContext, SearchItem};
use tokio_util::sync::CancellationToken;

use crate::util::{self, BuiltinPlugin, ItemDraft};

pub(crate) const META: util::PluginMeta = util::PluginMeta {
    id: "color-converter",
    name: "Color Converter",
    description: "Convert and preview HEX, RGB, HSL, and OKLCH colors",
    trigger: "color",
    icon_key: "palette",
    accent_hex: "#EC4899",
    category: "Developer",
    placeholder: "Enter #hex, 0xhex, white/gray, rgb(...), hsl(...), or oklch(...)",
    debounce_ms: 0,
};

#[derive(Clone, Default)]
pub(crate) struct ColorConverterPlugin;

impl ColorConverterPlugin {
    pub(crate) fn new() -> Self {
        Self
    }

    pub(crate) async fn run_query(
        &self,
        ctx: &QueryContext,
        cancel: &CancellationToken,
    ) -> Vec<SearchItem> {
        if cancel.is_cancelled() {
            return Vec::new();
        }
        let text = util::search_text(ctx);
        match util::normalized_trigger(ctx) {
            Some(trigger) if trigger.eq_ignore_ascii_case(META.trigger) => {
                if text.is_empty() {
                    vec![usage_hint(), screen_pick_item(SCREEN_PICK_HINT_SCORE)]
                } else if is_screen_eyedropper_query(text) {
                    vec![screen_pick_item(EYEDROPPER_SCORE)]
                } else {
                    match parse_color_with_mode(text, true) {
                        Some(color) => color_items(&color),
                        None => {
                            let suggestions = named_prefix_items(text);
                            if suggestions.is_empty() {
                                vec![hint_item(
                                    "color-converter:hint:invalid",
                                    "Not a color",
                                    USAGE_SUBTITLE,
                                )]
                            } else {
                                suggestions
                            }
                        }
                    }
                }
            }
            Some(_) => Vec::new(),
            None if let Some(color) = parse_color_with_mode(text, false) => {
                let score = if is_css_named_color(text) {
                    GLOBAL_NAMED_SCORE
                } else {
                    LITERAL_SCORE
                };
                color_items_scored(&color, score)
            }
            None if is_global_eyedropper_query(text) => {
                vec![screen_pick_item(EYEDROPPER_SCORE)]
            }
            None => Vec::new(),
        }
    }

    pub(crate) async fn run_execute(
        &self,
        action_id: &str,
        _payload: &str,
        cancel: &CancellationToken,
    ) -> anyhow::Result<PluginActionOutcome> {
        if action_id == PICK_SCREEN_ACTION {
            return pick_screen_color(cancel).await;
        }
        if cancel.is_cancelled() {
            anyhow::bail!("cancelled");
        }
        anyhow::bail!("unsupported color action `{action_id}`")
    }
}

impl BuiltinPlugin for ColorConverterPlugin {
    fn meta(&self) -> &'static util::PluginMeta {
        &META
    }

    fn query<'a>(
        &'a self,
        ctx: &'a QueryContext,
        cancel: &'a CancellationToken,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Vec<SearchItem>> + Send + 'a>> {
        util::box_future(self.run_query(ctx, cancel))
    }

    fn execute<'a>(
        &'a self,
        action_id: &'a str,
        payload: &'a str,
        cancel: &'a CancellationToken,
    ) -> std::pin::Pin<
        Box<dyn std::future::Future<Output = anyhow::Result<PluginActionOutcome>> + Send + 'a>,
    > {
        util::box_future(self.run_execute(action_id, payload, cancel))
    }
}

#[derive(Debug, Clone, Copy)]
struct Rgba {
    r: u8,
    g: u8,
    b: u8,
    a: u8,
    alpha: f64,
}

const USAGE_SUBTITLE: &str = "Use #hex, 0xhex, white/gray, rgb(...), hsl(...), or oklch(...)";
const LITERAL_SCORE: i64 = 900;
const GLOBAL_NAMED_SCORE: i64 = 5_000;

pub(crate) fn looks_like_color(input: &str) -> bool {
    is_global_eyedropper_query(input) || parse_color_with_mode(input, false).is_some()
}

#[cfg_attr(not(test), allow(dead_code))]
fn parse_color(input: &str) -> Option<Rgba> {
    parse_color_with_mode(input, false)
}

fn parse_color_with_mode(input: &str, allow_bare_hex: bool) -> Option<Rgba> {
    let text = input.trim();
    if text.is_empty() || text.chars().any(|ch| ch.is_control()) {
        return None;
    }
    if let Some(digits) = text.strip_prefix('#') {
        return parse_hex_digits(digits);
    }
    if let Some(digits) = strip_hex_prefix(text) {
        return parse_hex_digits(digits);
    }
    if let Some(color) = css_named_color(text) {
        return Some(color);
    }
    if allow_bare_hex && is_bare_hex(text) {
        return parse_hex_digits(text);
    }
    parse_function(text)
}

fn strip_hex_prefix(text: &str) -> Option<&str> {
    text.strip_prefix("0x").or_else(|| text.strip_prefix("0X"))
}

fn is_bare_hex(text: &str) -> bool {
    matches!(text.len(), 3 | 4 | 6 | 8) && text.chars().all(|ch| ch.is_ascii_hexdigit())
}

fn parse_hex_digits(digits: &str) -> Option<Rgba> {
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

fn from_bytes(r: u8, g: u8, b: u8, a: u8) -> Rgba {
    Rgba {
        r,
        g,
        b,
        a,
        alpha: if a == 255 { 1.0 } else { f64::from(a) / 255.0 },
    }
}

fn from_alpha(r: u8, g: u8, b: u8, alpha: f64) -> Rgba {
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
    if body.is_empty() || body.contains('(') || body.contains(')') {
        return None;
    }
    match name.as_str() {
        "rgb" | "rgba" => parse_rgb_body(body),
        "hsl" | "hsla" => parse_hsl_body(body),
        "oklch" => parse_oklch_body(body),
        _ => None,
    }
}

fn split_alpha(body: &str) -> Option<(&str, Option<&str>)> {
    let mut parts = body.split('/');
    let main = parts.next()?.trim();
    let alpha = parts.next().map(str::trim);
    if parts.next().is_some() || main.is_empty() {
        return None;
    }
    if let Some(alpha) = alpha
        && alpha.is_empty()
    {
        return None;
    }
    Some((main, alpha))
}

fn comma_components(main: &str) -> Option<Vec<&str>> {
    let mut parts = Vec::new();
    for part in main.split(',') {
        let part = part.trim();
        if part.is_empty() || part.split_whitespace().count() != 1 {
            return None;
        }
        parts.push(part);
    }
    Some(parts)
}

fn space_components(main: &str) -> Option<Vec<&str>> {
    let parts: Vec<&str> = main.split_whitespace().collect();
    if parts.is_empty() { None } else { Some(parts) }
}

fn parse_rgb_body(body: &str) -> Option<Rgba> {
    let (main, slash_alpha) = split_alpha(body)?;
    let (channels, alpha_text) = if main.contains(',') {
        if main.contains('/') {
            return None;
        }
        let parts = comma_components(main)?;
        match (parts.len(), slash_alpha) {
            (3, alpha) => (parts, alpha),
            (4, None) => {
                let alpha = parts[3];
                (parts[..3].to_vec(), Some(alpha))
            }
            _ => return None,
        }
    } else {
        let parts = space_components(main)?;
        if parts.len() != 3 {
            return None;
        }
        (parts, slash_alpha)
    };
    let r = parse_rgb_channel(channels[0])?;
    let g = parse_rgb_channel(channels[1])?;
    let b = parse_rgb_channel(channels[2])?;
    let alpha = match alpha_text {
        Some(text) => parse_alpha(text)?,
        None => 1.0,
    };
    Some(from_alpha(r, g, b, alpha))
}

fn parse_hsl_body(body: &str) -> Option<Rgba> {
    let (main, slash_alpha) = split_alpha(body)?;
    let (channels, alpha_text) = if main.contains(',') {
        let parts = comma_components(main)?;
        match (parts.len(), slash_alpha) {
            (3, alpha) => (parts, alpha),
            (4, None) => {
                let alpha = parts[3];
                (parts[..3].to_vec(), Some(alpha))
            }
            _ => return None,
        }
    } else {
        let parts = space_components(main)?;
        if parts.len() != 3 {
            return None;
        }
        (parts, slash_alpha)
    };
    let hue = parse_hue(channels[0])?;
    let saturation = parse_percent(channels[1])?;
    let lightness = parse_percent(channels[2])?;
    let alpha = match alpha_text {
        Some(text) => parse_alpha(text)?,
        None => 1.0,
    };
    Some(hsl_to_rgba(hue, saturation, lightness, alpha))
}

fn parse_oklch_body(body: &str) -> Option<Rgba> {
    if body.contains(',') {
        return None;
    }
    let (main, alpha_text) = split_alpha(body)?;
    let parts = space_components(main)?;
    if parts.len() != 3 {
        return None;
    }
    let lightness = parse_oklch_lightness(parts[0])?;
    let chroma = parse_chroma(parts[1])?;
    let hue = parse_hue(parts[2])?;
    let alpha = match alpha_text {
        Some(text) => parse_alpha(text)?,
        None => 1.0,
    };
    Some(oklch_to_rgba(lightness, chroma, hue, alpha))
}

fn parse_rgb_channel(text: &str) -> Option<u8> {
    if let Some(number) = text.strip_suffix('%') {
        let value = parse_number(number.trim())?;
        if !(0.0..=100.0).contains(&value) {
            return None;
        }
        Some(((value / 100.0) * 255.0).round() as u8)
    } else {
        let value = parse_number(text)?;
        if !(0.0..=255.0).contains(&value) {
            return None;
        }
        Some(value.round() as u8)
    }
}

fn parse_percent(text: &str) -> Option<f64> {
    let number = text.trim().strip_suffix('%')?;
    let value = parse_number(number.trim())?;
    if !(0.0..=100.0).contains(&value) {
        return None;
    }
    Some(value / 100.0)
}

fn parse_oklch_lightness(text: &str) -> Option<f64> {
    if text.trim().ends_with('%') {
        parse_percent(text)
    } else {
        let value = parse_number(text)?;
        if !(0.0..=1.0).contains(&value) {
            return None;
        }
        Some(value)
    }
}

fn parse_chroma(text: &str) -> Option<f64> {
    if text.contains('%') {
        return None;
    }
    let value = parse_number(text)?;
    if !(0.0..=1.0).contains(&value) {
        return None;
    }
    Some(value)
}

fn parse_hue(text: &str) -> Option<f64> {
    let text = text.trim();
    let text = text.strip_suffix("deg").map(str::trim).unwrap_or(text);
    let value = parse_number(text)?;
    if !value.is_finite() {
        return None;
    }
    Some(value.rem_euclid(360.0))
}

fn parse_alpha(text: &str) -> Option<f64> {
    if let Some(number) = text.trim().strip_suffix('%') {
        let value = parse_number(number.trim())?;
        if !(0.0..=100.0).contains(&value) {
            return None;
        }
        Some(value / 100.0)
    } else {
        let value = parse_number(text)?;
        if !(0.0..=1.0).contains(&value) {
            return None;
        }
        Some(value)
    }
}

fn parse_number(text: &str) -> Option<f64> {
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

fn srgb_to_linear(channel: f64) -> f64 {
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

fn channel_unit(channel: u8) -> f64 {
    f64::from(channel) / 255.0
}

fn unit_to_u8(channel: f64) -> u8 {
    (linear_to_srgb(channel) * 255.0).round() as u8
}

fn srgb_u8(channel: f64) -> u8 {
    (channel.clamp(0.0, 1.0) * 255.0).round() as u8
}

fn rgb_to_oklab(color: &Rgba) -> (f64, f64, f64) {
    let red = srgb_to_linear(channel_unit(color.r));
    let green = srgb_to_linear(channel_unit(color.g));
    let blue = srgb_to_linear(channel_unit(color.b));
    let l = 0.4122214708 * red + 0.5363325363 * green + 0.0514459929 * blue;
    let m = 0.2119034982 * red + 0.6806995451 * green + 0.1073969566 * blue;
    let s = 0.0883024619 * red + 0.2817188376 * green + 0.6299787005 * blue;
    let l = l.cbrt();
    let m = m.cbrt();
    let s = s.cbrt();
    let lightness = 0.2104542553 * l + 0.7936177850 * m - 0.0040720468 * s;
    let a = 1.9779984951 * l - 2.4285922050 * m + 0.4505937099 * s;
    let b = 0.0259040371 * l + 0.7827717662 * m - 0.8086757660 * s;
    (lightness, a, b)
}

fn oklab_to_linear(lightness: f64, a: f64, b: f64) -> (f64, f64, f64) {
    let l = lightness + 0.3963377774 * a + 0.2158037573 * b;
    let m = lightness - 0.1055613458 * a - 0.0638541728 * b;
    let s = lightness - 0.0894841775 * a - 1.2914855480 * b;
    let l = l.powi(3);
    let m = m.powi(3);
    let s = s.powi(3);
    let red = 4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s;
    let green = -1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s;
    let blue = -0.0041960863 * l - 0.7034186147 * m + 1.7076147010 * s;
    (red, green, blue)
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
    let red = srgb_u8(hue_channel(pivot, queue, hue + 1.0 / 3.0));
    let green = srgb_u8(hue_channel(pivot, queue, hue));
    let blue = srgb_u8(hue_channel(pivot, queue, hue - 1.0 / 3.0));
    from_alpha(red, green, blue, alpha)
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

fn opaque_hex(color: &Rgba) -> String {
    format!("#{:02X}{:02X}{:02X}", color.r, color.g, color.b)
}

fn format_hex(color: &Rgba) -> String {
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

fn format_rgb(color: &Rgba) -> String {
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

fn format_hsl(color: &Rgba) -> String {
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

fn format_oklch(color: &Rgba) -> String {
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

fn format_gpui(color: &Rgba) -> String {
    if color.a == 255 {
        format!("rgb_u8({}, {}, {})", color.r, color.g, color.b)
    } else {
        format!(
            "rgba_u8({}, {}, {}, {})",
            color.r, color.g, color.b, color.a
        )
    }
}

fn nearest_tailwind_name(color: &Rgba) -> String {
    let (lightness, a, b) = rgb_to_oklab(color);
    let mut best_name = TAILWIND[0].0;
    let mut best_distance = f64::MAX;
    for (name, packed) in TAILWIND {
        let sample = from_bytes(
            ((packed >> 16) & 0xFF) as u8,
            ((packed >> 8) & 0xFF) as u8,
            (packed & 0xFF) as u8,
            255,
        );
        let (sample_l, sample_a, sample_b) = rgb_to_oklab(&sample);
        let distance =
            (lightness - sample_l).powi(2) + (a - sample_a).powi(2) + (b - sample_b).powi(2);
        if distance < best_distance
            || ((distance - best_distance).abs() <= 1.0e-12 && *name < best_name)
        {
            best_distance = distance;
            best_name = *name;
        }
    }
    best_name.to_owned()
}

fn color_items(color: &Rgba) -> Vec<SearchItem> {
    color_items_scored(color, LITERAL_SCORE)
}

fn color_items_scored(color: &Rgba, base: i64) -> Vec<SearchItem> {
    let swatch = opaque_hex(color);
    let rows = [
        ("hex", "HEX", format_hex(color)),
        ("rgb", "RGB", format_rgb(color)),
        ("hsl", "HSL", format_hsl(color)),
        ("oklch", "OKLCH", format_oklch(color)),
        ("tailwind", "Tailwind", nearest_tailwind_name(color)),
        ("gpui", "GPUI", format_gpui(color)),
    ];
    rows.into_iter()
        .enumerate()
        .map(|(index, (key, subtitle, title))| {
            util::draft_item(ItemDraft {
                id: format!("color-converter:{key}"),
                title: title.clone(),
                subtitle: subtitle.to_owned(),
                kind: ItemKind::Plugin,
                icon_key: "palette".to_owned(),
                path: None,
                preview_text: Some(swatch.clone()),
                badge: Some(swatch.clone()),
                score: base - index as i64 * 10,
                primary: ItemAction::CopyText { text: title },
                secondary: Vec::new(),
            })
        })
        .collect()
}

fn usage_hint() -> SearchItem {
    let query = format!("{} ", META.trigger);
    util::draft_item(ItemDraft {
        id: "color-converter:hint:usage".to_owned(),
        title: "Enter a color".to_owned(),
        subtitle: USAGE_SUBTITLE.to_owned(),
        kind: ItemKind::Plugin,
        icon_key: "palette".to_owned(),
        path: None,
        preview_text: None,
        badge: Some(query.clone()),
        score: 1,
        primary: ItemAction::CompleteQuery { query },
        secondary: Vec::new(),
    })
}

fn hint_item(id: &str, title: &str, subtitle: &str) -> SearchItem {
    util::draft_item(ItemDraft {
        id: id.to_owned(),
        title: title.to_owned(),
        subtitle: subtitle.to_owned(),
        kind: ItemKind::Plugin,
        icon_key: "palette".to_owned(),
        path: None,
        preview_text: None,
        badge: None,
        score: 1,
        primary: ItemAction::CopyText {
            text: title.to_owned(),
        },
        secondary: Vec::new(),
    })
}

const TAILWIND: &[(&str, u32)] = &[
    ("black", 0x000000),
    ("white", 0xFFFFFF),
    ("slate-50", 0xF8FAFC),
    ("slate-100", 0xF1F5F9),
    ("slate-200", 0xE2E8F0),
    ("slate-300", 0xCBD5E1),
    ("slate-400", 0x94A3B8),
    ("slate-500", 0x64748B),
    ("slate-600", 0x475569),
    ("slate-700", 0x334155),
    ("slate-800", 0x1E293B),
    ("slate-900", 0x0F172A),
    ("slate-950", 0x020617),
    ("gray-50", 0xF9FAFB),
    ("gray-100", 0xF3F4F6),
    ("gray-200", 0xE5E7EB),
    ("gray-300", 0xD1D5DB),
    ("gray-400", 0x9CA3AF),
    ("gray-500", 0x6B7280),
    ("gray-600", 0x4B5563),
    ("gray-700", 0x374151),
    ("gray-800", 0x1F2937),
    ("gray-900", 0x111827),
    ("gray-950", 0x030712),
    ("zinc-50", 0xFAFAFA),
    ("zinc-100", 0xF4F4F5),
    ("zinc-200", 0xE4E4E7),
    ("zinc-300", 0xD4D4D8),
    ("zinc-400", 0xA1A1AA),
    ("zinc-500", 0x71717A),
    ("zinc-600", 0x52525B),
    ("zinc-700", 0x3F3F46),
    ("zinc-800", 0x27272A),
    ("zinc-900", 0x18181B),
    ("zinc-950", 0x09090B),
    ("neutral-50", 0xFAFAFA),
    ("neutral-100", 0xF5F5F5),
    ("neutral-200", 0xE5E5E5),
    ("neutral-300", 0xD4D4D4),
    ("neutral-400", 0xA3A3A3),
    ("neutral-500", 0x737373),
    ("neutral-600", 0x525252),
    ("neutral-700", 0x404040),
    ("neutral-800", 0x262626),
    ("neutral-900", 0x171717),
    ("neutral-950", 0x0A0A0A),
    ("stone-50", 0xFAFAF9),
    ("stone-100", 0xF5F5F4),
    ("stone-200", 0xE7E5E4),
    ("stone-300", 0xD6D3D1),
    ("stone-400", 0xA8A29E),
    ("stone-500", 0x78716C),
    ("stone-600", 0x57534E),
    ("stone-700", 0x44403C),
    ("stone-800", 0x292524),
    ("stone-900", 0x1C1917),
    ("stone-950", 0x0C0A09),
    ("red-50", 0xFEF2F2),
    ("red-100", 0xFEE2E2),
    ("red-200", 0xFECACA),
    ("red-300", 0xFCA5A5),
    ("red-400", 0xF87171),
    ("red-500", 0xEF4444),
    ("red-600", 0xDC2626),
    ("red-700", 0xB91C1C),
    ("red-800", 0x991B1B),
    ("red-900", 0x7F1D1D),
    ("red-950", 0x450A0A),
    ("orange-50", 0xFFF7ED),
    ("orange-100", 0xFFEDD5),
    ("orange-200", 0xFED7AA),
    ("orange-300", 0xFDBA74),
    ("orange-400", 0xFB923C),
    ("orange-500", 0xF97316),
    ("orange-600", 0xEA580C),
    ("orange-700", 0xC2410C),
    ("orange-800", 0x9A3412),
    ("orange-900", 0x7C2D12),
    ("orange-950", 0x431407),
    ("amber-50", 0xFFFBEB),
    ("amber-100", 0xFEF3C7),
    ("amber-200", 0xFDE68A),
    ("amber-300", 0xFCD34D),
    ("amber-400", 0xFBBF24),
    ("amber-500", 0xF59E0B),
    ("amber-600", 0xD97706),
    ("amber-700", 0xB45309),
    ("amber-800", 0x92400E),
    ("amber-900", 0x78350F),
    ("amber-950", 0x451A03),
    ("yellow-50", 0xFEFCE8),
    ("yellow-100", 0xFEF9C3),
    ("yellow-200", 0xFEF08A),
    ("yellow-300", 0xFDE047),
    ("yellow-400", 0xFACC15),
    ("yellow-500", 0xEAB308),
    ("yellow-600", 0xCA8A04),
    ("yellow-700", 0xA16207),
    ("yellow-800", 0x854D0E),
    ("yellow-900", 0x713F12),
    ("yellow-950", 0x422006),
    ("lime-50", 0xF7FEE7),
    ("lime-100", 0xECFCCB),
    ("lime-200", 0xD9F99D),
    ("lime-300", 0xBEF264),
    ("lime-400", 0xA3E635),
    ("lime-500", 0x84CC16),
    ("lime-600", 0x65A30D),
    ("lime-700", 0x4D7C0F),
    ("lime-800", 0x3F6212),
    ("lime-900", 0x365314),
    ("lime-950", 0x1A2E05),
    ("green-50", 0xF0FDF4),
    ("green-100", 0xDCFCE7),
    ("green-200", 0xBBF7D0),
    ("green-300", 0x86EFAC),
    ("green-400", 0x4ADE80),
    ("green-500", 0x22C55E),
    ("green-600", 0x16A34A),
    ("green-700", 0x15803D),
    ("green-800", 0x166534),
    ("green-900", 0x14532D),
    ("green-950", 0x052E16),
    ("emerald-50", 0xECFDF5),
    ("emerald-100", 0xD1FAE5),
    ("emerald-200", 0xA7F3D0),
    ("emerald-300", 0x6EE7B7),
    ("emerald-400", 0x34D399),
    ("emerald-500", 0x10B981),
    ("emerald-600", 0x059669),
    ("emerald-700", 0x047857),
    ("emerald-800", 0x065F46),
    ("emerald-900", 0x064E3B),
    ("emerald-950", 0x022C22),
    ("teal-50", 0xF0FDFA),
    ("teal-100", 0xCCFBF1),
    ("teal-200", 0x99F6E4),
    ("teal-300", 0x5EEAD4),
    ("teal-400", 0x2DD4BF),
    ("teal-500", 0x14B8A6),
    ("teal-600", 0x0D9488),
    ("teal-700", 0x0F766E),
    ("teal-800", 0x115E59),
    ("teal-900", 0x134E4A),
    ("teal-950", 0x042F2E),
    ("cyan-50", 0xECFEFF),
    ("cyan-100", 0xCFFAFE),
    ("cyan-200", 0xA5F3FC),
    ("cyan-300", 0x67E8F9),
    ("cyan-400", 0x22D3EE),
    ("cyan-500", 0x06B6D4),
    ("cyan-600", 0x0891B2),
    ("cyan-700", 0x0E7490),
    ("cyan-800", 0x155E75),
    ("cyan-900", 0x164E63),
    ("cyan-950", 0x083344),
    ("sky-50", 0xF0F9FF),
    ("sky-100", 0xE0F2FE),
    ("sky-200", 0xBAE6FD),
    ("sky-300", 0x7DD3FC),
    ("sky-400", 0x38BDF8),
    ("sky-500", 0x0EA5E9),
    ("sky-600", 0x0284C7),
    ("sky-700", 0x0369A1),
    ("sky-800", 0x075985),
    ("sky-900", 0x0C4A6E),
    ("sky-950", 0x082F49),
    ("blue-50", 0xEFF6FF),
    ("blue-100", 0xDBEAFE),
    ("blue-200", 0xBFDBFE),
    ("blue-300", 0x93C5FD),
    ("blue-400", 0x60A5FA),
    ("blue-500", 0x3B82F6),
    ("blue-600", 0x2563EB),
    ("blue-700", 0x1D4ED8),
    ("blue-800", 0x1E40AF),
    ("blue-900", 0x1E3A8A),
    ("blue-950", 0x172554),
    ("indigo-50", 0xEEF2FF),
    ("indigo-100", 0xE0E7FF),
    ("indigo-200", 0xC7D2FE),
    ("indigo-300", 0xA5B4FC),
    ("indigo-400", 0x818CF8),
    ("indigo-500", 0x6366F1),
    ("indigo-600", 0x4F46E5),
    ("indigo-700", 0x4338CA),
    ("indigo-800", 0x3730A3),
    ("indigo-900", 0x312E81),
    ("indigo-950", 0x1E1B4B),
    ("violet-50", 0xF5F3FF),
    ("violet-100", 0xEDE9FE),
    ("violet-200", 0xDDD6FE),
    ("violet-300", 0xC4B5FD),
    ("violet-400", 0xA78BFA),
    ("violet-500", 0x8B5CF6),
    ("violet-600", 0x7C3AED),
    ("violet-700", 0x6D28D9),
    ("violet-800", 0x5B21B6),
    ("violet-900", 0x4C1D95),
    ("violet-950", 0x2E1065),
    ("purple-50", 0xFAF5FF),
    ("purple-100", 0xF3E8FF),
    ("purple-200", 0xE9D5FF),
    ("purple-300", 0xD8B4FE),
    ("purple-400", 0xC084FC),
    ("purple-500", 0xA855F7),
    ("purple-600", 0x9333EA),
    ("purple-700", 0x7E22CE),
    ("purple-800", 0x6B21A8),
    ("purple-900", 0x581C87),
    ("purple-950", 0x3B0764),
    ("fuchsia-50", 0xFDF4FF),
    ("fuchsia-100", 0xFAE8FF),
    ("fuchsia-200", 0xF5D0FE),
    ("fuchsia-300", 0xF0ABFC),
    ("fuchsia-400", 0xE879F9),
    ("fuchsia-500", 0xD946EF),
    ("fuchsia-600", 0xC026D3),
    ("fuchsia-700", 0xA21CAF),
    ("fuchsia-800", 0x86198F),
    ("fuchsia-900", 0x701A75),
    ("fuchsia-950", 0x4A044E),
    ("pink-50", 0xFDF2F8),
    ("pink-100", 0xFCE7F3),
    ("pink-200", 0xFBCFE8),
    ("pink-300", 0xF9A8D4),
    ("pink-400", 0xF472B6),
    ("pink-500", 0xEC4899),
    ("pink-600", 0xDB2777),
    ("pink-700", 0xBE185D),
    ("pink-800", 0x9D174D),
    ("pink-900", 0x831843),
    ("pink-950", 0x500724),
    ("rose-50", 0xFFF1F2),
    ("rose-100", 0xFFE4E6),
    ("rose-200", 0xFECDD3),
    ("rose-300", 0xFDA4AF),
    ("rose-400", 0xFB7185),
    ("rose-500", 0xF43F5E),
    ("rose-600", 0xE11D48),
    ("rose-700", 0xBE123C),
    ("rose-800", 0x9F1239),
    ("rose-900", 0x881337),
    ("rose-950", 0x4C0519),
];

fn is_css_named_color(input: &str) -> bool {
    css_named_color(input).is_some()
}

fn css_named_color(input: &str) -> Option<Rgba> {
    let key = input.trim().to_ascii_lowercase();
    if key.is_empty() {
        return None;
    }
    let index = CSS_NAMED
        .binary_search_by_key(&key.as_str(), |(name, _, _)| *name)
        .ok()?;
    let (_, rgb, alpha) = CSS_NAMED[index];
    Some(from_bytes(
        ((rgb >> 16) & 0xFF) as u8,
        ((rgb >> 8) & 0xFF) as u8,
        (rgb & 0xFF) as u8,
        alpha,
    ))
}

fn named_prefix_hit(name: &str, prefix: &str) -> bool {
    let folded_name = fold_grey(name);
    let folded_prefix = fold_grey(prefix);
    name.starts_with(prefix)
        || folded_name.starts_with(prefix)
        || name.starts_with(&folded_prefix)
        || folded_name.starts_with(&folded_prefix)
}

fn fold_grey(text: &str) -> String {
    text.replace("grey", "gray")
}

fn named_prefix_items(prefix: &str) -> Vec<SearchItem> {
    let prefix = prefix.trim().to_ascii_lowercase();
    if prefix.is_empty() || !prefix.chars().all(|ch| ch.is_ascii_alphabetic()) {
        return Vec::new();
    }
    CSS_NAMED
        .iter()
        .filter(|(name, _, _)| named_prefix_hit(name, &prefix))
        .take(8)
        .enumerate()
        .map(|(index, (name, rgb, alpha))| {
            let color = from_bytes(
                ((rgb >> 16) & 0xFF) as u8,
                ((rgb >> 8) & 0xFF) as u8,
                (rgb & 0xFF) as u8,
                *alpha,
            );
            let hex = format_hex(&color);
            let swatch = opaque_hex(&color);
            util::draft_item(ItemDraft {
                id: format!("color-converter:suggest:{name}"),
                title: (*name).to_owned(),
                subtitle: hex.clone(),
                kind: ItemKind::Plugin,
                icon_key: "palette".to_owned(),
                path: None,
                preview_text: Some(swatch.clone()),
                badge: Some(hex.clone()),
                score: 760 - index as i64 * 10,
                primary: ItemAction::CopyText { text: hex },
                secondary: vec![util::named(
                    "complete",
                    "Use this color",
                    "",
                    ItemAction::CompleteQuery {
                        query: format!("color {name}"),
                    },
                )],
            })
        })
        .collect()
}

/// CSS Color Level 4 named colors (148) plus `transparent`.
const CSS_NAMED: &[(&str, u32, u8)] = &[
    ("aliceblue", 0xF0F8FF, 255),
    ("antiquewhite", 0xFAEBD7, 255),
    ("aqua", 0x00FFFF, 255),
    ("aquamarine", 0x7FFFD4, 255),
    ("azure", 0xF0FFFF, 255),
    ("beige", 0xF5F5DC, 255),
    ("bisque", 0xFFE4C4, 255),
    ("black", 0x000000, 255),
    ("blanchedalmond", 0xFFEBCD, 255),
    ("blue", 0x0000FF, 255),
    ("blueviolet", 0x8A2BE2, 255),
    ("brown", 0xA52A2A, 255),
    ("burlywood", 0xDEB887, 255),
    ("cadetblue", 0x5F9EA0, 255),
    ("chartreuse", 0x7FFF00, 255),
    ("chocolate", 0xD2691E, 255),
    ("coral", 0xFF7F50, 255),
    ("cornflowerblue", 0x6495ED, 255),
    ("cornsilk", 0xFFF8DC, 255),
    ("crimson", 0xDC143C, 255),
    ("cyan", 0x00FFFF, 255),
    ("darkblue", 0x00008B, 255),
    ("darkcyan", 0x008B8B, 255),
    ("darkgoldenrod", 0xB8860B, 255),
    ("darkgray", 0xA9A9A9, 255),
    ("darkgreen", 0x006400, 255),
    ("darkgrey", 0xA9A9A9, 255),
    ("darkkhaki", 0xBDB76B, 255),
    ("darkmagenta", 0x8B008B, 255),
    ("darkolivegreen", 0x556B2F, 255),
    ("darkorange", 0xFF8C00, 255),
    ("darkorchid", 0x9932CC, 255),
    ("darkred", 0x8B0000, 255),
    ("darksalmon", 0xE9967A, 255),
    ("darkseagreen", 0x8FBC8F, 255),
    ("darkslateblue", 0x483D8B, 255),
    ("darkslategray", 0x2F4F4F, 255),
    ("darkslategrey", 0x2F4F4F, 255),
    ("darkturquoise", 0x00CED1, 255),
    ("darkviolet", 0x9400D3, 255),
    ("deeppink", 0xFF1493, 255),
    ("deepskyblue", 0x00BFFF, 255),
    ("dimgray", 0x696969, 255),
    ("dimgrey", 0x696969, 255),
    ("dodgerblue", 0x1E90FF, 255),
    ("firebrick", 0xB22222, 255),
    ("floralwhite", 0xFFFAF0, 255),
    ("forestgreen", 0x228B22, 255),
    ("fuchsia", 0xFF00FF, 255),
    ("gainsboro", 0xDCDCDC, 255),
    ("ghostwhite", 0xF8F8FF, 255),
    ("gold", 0xFFD700, 255),
    ("goldenrod", 0xDAA520, 255),
    ("gray", 0x808080, 255),
    ("green", 0x008000, 255),
    ("greenyellow", 0xADFF2F, 255),
    ("grey", 0x808080, 255),
    ("honeydew", 0xF0FFF0, 255),
    ("hotpink", 0xFF69B4, 255),
    ("indianred", 0xCD5C5C, 255),
    ("indigo", 0x4B0082, 255),
    ("ivory", 0xFFFFF0, 255),
    ("khaki", 0xF0E68C, 255),
    ("lavender", 0xE6E6FA, 255),
    ("lavenderblush", 0xFFF0F5, 255),
    ("lawngreen", 0x7CFC00, 255),
    ("lemonchiffon", 0xFFFACD, 255),
    ("lightblue", 0xADD8E6, 255),
    ("lightcoral", 0xF08080, 255),
    ("lightcyan", 0xE0FFFF, 255),
    ("lightgoldenrodyellow", 0xFAFAD2, 255),
    ("lightgray", 0xD3D3D3, 255),
    ("lightgreen", 0x90EE90, 255),
    ("lightgrey", 0xD3D3D3, 255),
    ("lightpink", 0xFFB6C1, 255),
    ("lightsalmon", 0xFFA07A, 255),
    ("lightseagreen", 0x20B2AA, 255),
    ("lightskyblue", 0x87CEFA, 255),
    ("lightslategray", 0x778899, 255),
    ("lightslategrey", 0x778899, 255),
    ("lightsteelblue", 0xB0C4DE, 255),
    ("lightyellow", 0xFFFFE0, 255),
    ("lime", 0x00FF00, 255),
    ("limegreen", 0x32CD32, 255),
    ("linen", 0xFAF0E6, 255),
    ("magenta", 0xFF00FF, 255),
    ("maroon", 0x800000, 255),
    ("mediumaquamarine", 0x66CDAA, 255),
    ("mediumblue", 0x0000CD, 255),
    ("mediumorchid", 0xBA55D3, 255),
    ("mediumpurple", 0x9370DB, 255),
    ("mediumseagreen", 0x3CB371, 255),
    ("mediumslateblue", 0x7B68EE, 255),
    ("mediumspringgreen", 0x00FA9A, 255),
    ("mediumturquoise", 0x48D1CC, 255),
    ("mediumvioletred", 0xC71585, 255),
    ("midnightblue", 0x191970, 255),
    ("mintcream", 0xF5FFFA, 255),
    ("mistyrose", 0xFFE4E1, 255),
    ("moccasin", 0xFFE4B5, 255),
    ("navajowhite", 0xFFDEAD, 255),
    ("navy", 0x000080, 255),
    ("oldlace", 0xFDF5E6, 255),
    ("olive", 0x808000, 255),
    ("olivedrab", 0x6B8E23, 255),
    ("orange", 0xFFA500, 255),
    ("orangered", 0xFF4500, 255),
    ("orchid", 0xDA70D6, 255),
    ("palegoldenrod", 0xEEE8AA, 255),
    ("palegreen", 0x98FB98, 255),
    ("paleturquoise", 0xAFEEEE, 255),
    ("palevioletred", 0xDB7093, 255),
    ("papayawhip", 0xFFEFD5, 255),
    ("peachpuff", 0xFFDAB9, 255),
    ("peru", 0xCD853F, 255),
    ("pink", 0xFFC0CB, 255),
    ("plum", 0xDDA0DD, 255),
    ("powderblue", 0xB0E0E6, 255),
    ("purple", 0x800080, 255),
    ("rebeccapurple", 0x663399, 255),
    ("red", 0xFF0000, 255),
    ("rosybrown", 0xBC8F8F, 255),
    ("royalblue", 0x4169E1, 255),
    ("saddlebrown", 0x8B4513, 255),
    ("salmon", 0xFA8072, 255),
    ("sandybrown", 0xF4A460, 255),
    ("seagreen", 0x2E8B57, 255),
    ("seashell", 0xFFF5EE, 255),
    ("sienna", 0xA0522D, 255),
    ("silver", 0xC0C0C0, 255),
    ("skyblue", 0x87CEEB, 255),
    ("slateblue", 0x6A5ACD, 255),
    ("slategray", 0x708090, 255),
    ("slategrey", 0x708090, 255),
    ("snow", 0xFFFAFA, 255),
    ("springgreen", 0x00FF7F, 255),
    ("steelblue", 0x4682B4, 255),
    ("tan", 0xD2B48C, 255),
    ("teal", 0x008080, 255),
    ("thistle", 0xD8BFD8, 255),
    ("tomato", 0xFF6347, 255),
    ("transparent", 0x000000, 0),
    ("turquoise", 0x40E0D0, 255),
    ("violet", 0xEE82EE, 255),
    ("wheat", 0xF5DEB3, 255),
    ("white", 0xFFFFFF, 255),
    ("whitesmoke", 0xF5F5F5, 255),
    ("yellow", 0xFFFF00, 255),
    ("yellowgreen", 0x9ACD32, 255),
];

const PICK_SCREEN_ACTION: &str = "pick-screen";
const EYEDROPPER_SCORE: i64 = 9_600;
const SCREEN_PICK_HINT_SCORE: i64 = 0;
const EYEDROPPER_KEYWORDS: &[&str] = &[
    "拾色",
    "拾色器",
    "取色",
    "取色器",
    "吸管",
    "屏幕取色",
    "eyedropper",
    "color picker",
    "pick color",
];

fn folded_query(input: &str) -> String {
    input.trim().to_ascii_lowercase()
}

fn is_global_eyedropper_query(input: &str) -> bool {
    let folded = folded_query(input);
    !folded.is_empty()
        && EYEDROPPER_KEYWORDS
            .iter()
            .any(|keyword| folded == *keyword || folded.contains(keyword))
}

fn is_screen_eyedropper_query(input: &str) -> bool {
    let folded = folded_query(input);
    if folded.is_empty() {
        return false;
    }
    if is_global_eyedropper_query(&folded) {
        return true;
    }
    matches!(
        folded.as_str(),
        "pick" | "picker" | "color pick" | "eyedrop" | "loupe" | "sampler" | "screen picker"
    ) || folded.split_whitespace().any(|token| {
        matches!(
            token,
            "pick" | "picker" | "eyedropper" | "loupe" | "sampler" | "eyedrop"
        ) || token.contains("拾色")
            || token.contains("取色")
            || token.contains("吸管")
    })
}

fn screen_pick_item(score: i64) -> SearchItem {
    util::draft_item(ItemDraft {
        id: "color-converter:action:pick-screen".to_owned(),
        title: "Pick Color from Screen".to_owned(),
        subtitle: "Open native eyedropper loupe, copy #HEX, and inspect all formats".to_owned(),
        kind: ItemKind::Plugin,
        icon_key: "palette".to_owned(),
        path: None,
        preview_text: None,
        badge: Some("Eyedropper".to_owned()),
        score,
        primary: ItemAction::ExecutePlugin {
            plugin_id: META.id.to_owned(),
            action_id: PICK_SCREEN_ACTION.to_owned(),
            payload: String::new(),
        },
        secondary: Vec::new(),
    })
}

fn cancelled_pick_outcome() -> PluginActionOutcome {
    PluginActionOutcome {
        close_launcher: false,
        toast: Some("Color picking cancelled".to_owned()),
        ..PluginActionOutcome::default()
    }
}

fn outcome_for_sampled_color(picked: Option<String>) -> PluginActionOutcome {
    match picked {
        Some(hex) => PluginActionOutcome {
            close_launcher: false,
            copy_text: Some(hex.clone()),
            replace_query: Some(format!("color {hex}")),
            toast: Some(format!("Picked {hex} · copied to clipboard")),
            ..PluginActionOutcome::default()
        },
        None => cancelled_pick_outcome(),
    }
}

async fn pick_screen_color(cancel: &CancellationToken) -> anyhow::Result<PluginActionOutcome> {
    let picked = tokio::select! {
        biased;
        _ = cancel.cancelled() => return Ok(cancelled_pick_outcome()),
        picked = sample_screen_color() => picked?,
    };
    Ok(outcome_for_sampled_color(picked))
}

#[cfg(any(test, target_os = "macos"))]
fn srgb_components_to_hex(red: f64, green: f64, blue: f64) -> String {
    fn channel(value: f64) -> u8 {
        if value.is_nan() {
            return 0;
        }
        srgb_u8(value)
    }
    format!(
        "#{:02X}{:02X}{:02X}",
        channel(red),
        channel(green),
        channel(blue)
    )
}

#[cfg(any(test, target_os = "linux"))]
mod picker_parse {
    pub(super) fn parse_picker_output(text: &str) -> Option<String> {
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
}

#[cfg(target_os = "macos")]
async fn sample_screen_color() -> anyhow::Result<Option<String>> {
    macos_sampler::pick_color().await
}

#[cfg(target_os = "linux")]
async fn sample_screen_color() -> anyhow::Result<Option<String>> {
    const CANDIDATES: &[(&str, &[&str])] = &[
        ("hyprpicker", &["-n", "-f", "hex"]),
        ("xcolor", &[]),
        ("zenity", &["--color-selection"]),
    ];
    for (program, args) in CANDIDATES {
        match run_external_picker(program, args).await {
            PickerAttempt::Missing => continue,
            PickerAttempt::Cancelled => return Ok(None),
            PickerAttempt::Picked(hex) => return Ok(Some(hex)),
            PickerAttempt::Failed(error) => {
                anyhow::bail!("failed to launch `{program}`: {error}");
            }
        }
    }
    anyhow::bail!(
        "No screen color picker found. Install `hyprpicker`, `xcolor`, or `zenity`, then try Pick Color from Screen again."
    )
}

#[cfg(target_os = "linux")]
enum PickerAttempt {
    Missing,
    Cancelled,
    Picked(String),
    Failed(std::io::Error),
}

#[cfg(target_os = "linux")]
async fn run_external_picker(program: &str, args: &[&str]) -> PickerAttempt {
    let result = tokio::process::Command::new(program)
        .args(args)
        .kill_on_drop(true)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .output()
        .await;
    match result {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => PickerAttempt::Missing,
        Err(error) => PickerAttempt::Failed(error),
        Ok(output) => {
            match picker_parse::parse_picker_output(&String::from_utf8_lossy(&output.stdout)) {
                Some(hex) => PickerAttempt::Picked(hex),
                None => PickerAttempt::Cancelled,
            }
        }
    }
}

#[cfg(target_os = "windows")]
fn sample_screen_color() -> impl std::future::Future<Output = anyhow::Result<Option<String>>> + Send
{
    std::future::ready(Err(anyhow::anyhow!(
        "Screen color picking is not available on Windows yet. Copy a #RRGGBB value and search `color #RRGGBB`."
    )))
}

#[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
fn sample_screen_color() -> impl std::future::Future<Output = anyhow::Result<Option<String>>> + Send
{
    std::future::ready(Err(anyhow::anyhow!(
        "Screen color picking is not supported on this operating system. Paste a #RRGGBB value after `color `."
    )))
}

#[cfg(target_os = "macos")]
mod macos_sampler {
    use std::ffi::{c_char, c_void};
    use std::sync::Mutex;

    use tokio::sync::oneshot;

    const BLOCK_HAS_COPY_DISPOSE: i32 = 1 << 25;

    #[repr(C)]
    struct BlockDescriptor {
        reserved: usize,
        size: usize,
        copy: unsafe extern "C" fn(*mut c_void, *mut c_void),
        dispose: unsafe extern "C" fn(*mut c_void),
    }

    #[repr(C)]
    struct SamplerBlock {
        isa: *mut c_void,
        flags: i32,
        reserved: i32,
        invoke: unsafe extern "C" fn(*mut SamplerBlock, *mut c_void),
        descriptor: *const BlockDescriptor,
        context: *mut SamplerContext,
    }

    struct SamplerContext {
        sender: Mutex<Option<oneshot::Sender<anyhow::Result<Option<String>>>>>,
        sampler: *mut c_void,
    }

    #[allow(clippy::duplicated_attributes)]
    #[link(name = "objc", kind = "dylib")]
    #[link(name = "Foundation", kind = "framework")]
    #[link(name = "AppKit", kind = "framework")]
    unsafe extern "C" {
        fn objc_getClass(name: *const c_char) -> *mut c_void;
        fn sel_registerName(name: *const c_char) -> *const c_void;
        fn objc_msgSend();
        fn objc_autoreleasePoolPush() -> *mut c_void;
        fn objc_autoreleasePoolPop(pool: *mut c_void);
    }

    #[link(name = "System", kind = "dylib")]
    unsafe extern "C" {
        static _NSConcreteStackBlock: c_void;
        static _dispatch_main_q: c_void;
        fn dispatch_async_f(
            queue: *mut c_void,
            context: *mut c_void,
            work: unsafe extern "C" fn(*mut c_void),
        );
        fn _Block_copy(block: *const c_void) -> *mut c_void;
        fn _Block_release(block: *const c_void);
    }

    static BLOCK_DESCRIPTOR: BlockDescriptor = BlockDescriptor {
        reserved: 0,
        size: std::mem::size_of::<SamplerBlock>(),
        copy: copy_block,
        dispose: dispose_block,
    };

    pub(super) async fn pick_color() -> anyhow::Result<Option<String>> {
        let (sender, receiver) = oneshot::channel();
        let context = Box::new(SamplerContext {
            sender: Mutex::new(Some(sender)),
            sampler: std::ptr::null_mut(),
        });
        unsafe {
            let queue = std::ptr::addr_of!(_dispatch_main_q).cast_mut().cast();
            dispatch_async_f(queue, Box::into_raw(context).cast(), present_sampler);
        }
        match receiver.await {
            Ok(result) => result,
            Err(_closed) => Ok(None),
        }
    }

    unsafe extern "C" fn present_sampler(raw: *mut c_void) {
        if raw.is_null() {
            return;
        }
        unsafe {
            let pool = objc_autoreleasePoolPush();
            show_sampler(raw.cast());
            objc_autoreleasePoolPop(pool);
        }
    }

    unsafe fn show_sampler(context: *mut SamplerContext) {
        unsafe {
            let class = objc_getClass(c"NSColorSampler".as_ptr());
            if class.is_null() {
                fail(
                    context,
                    "NSColorSampler is unavailable on this macOS version",
                );
                return;
            }
            let sampler = msg0(msg0(class, selector(c"alloc")), selector(c"init"));
            if sampler.is_null() {
                fail(context, "failed to create NSColorSampler");
                return;
            }
            (*context).sampler = sampler;
            let mut stack = SamplerBlock {
                isa: std::ptr::addr_of!(_NSConcreteStackBlock).cast_mut(),
                flags: BLOCK_HAS_COPY_DISPOSE,
                reserved: 0,
                invoke: invoke_pick,
                descriptor: &BLOCK_DESCRIPTOR,
                context,
            };
            let copied = _Block_copy(std::ptr::addr_of_mut!(stack).cast());
            if copied.is_null() {
                fail(context, "failed to copy the eyedropper block");
                return;
            }
            msg_void1(
                sampler,
                selector(c"showSamplerWithSelectionHandler:"),
                copied,
            );
            _Block_release(copied);
        }
    }

    unsafe extern "C" fn copy_block(dst: *mut c_void, src: *mut c_void) {
        if dst.is_null() || src.is_null() {
            return;
        }
        unsafe {
            let dst = &mut *dst.cast::<SamplerBlock>();
            let src = &mut *src.cast::<SamplerBlock>();
            dst.context = src.context;
            src.context = std::ptr::null_mut();
        }
    }

    unsafe extern "C" fn dispose_block(block: *mut c_void) {
        if block.is_null() {
            return;
        }
        unsafe {
            let block = &mut *block.cast::<SamplerBlock>();
            if block.context.is_null() {
                return;
            }
            let context = Box::from_raw(block.context);
            block.context = std::ptr::null_mut();
            release_object(context.sampler);
        }
    }

    unsafe extern "C" fn invoke_pick(block: *mut SamplerBlock, ns_color: *mut c_void) {
        if block.is_null() {
            return;
        }
        unsafe {
            let pool = objc_autoreleasePoolPush();
            let context = (*block).context;
            if !context.is_null() {
                let result = if ns_color.is_null() {
                    Ok(None)
                } else {
                    read_srgb_hex(ns_color).map(Some)
                };
                send_result(&*context, result);
            }
            objc_autoreleasePoolPop(pool);
        }
    }

    unsafe fn read_srgb_hex(ns_color: *mut c_void) -> anyhow::Result<String> {
        unsafe {
            let spaces = objc_getClass(c"NSColorSpace".as_ptr());
            if spaces.is_null() {
                anyhow::bail!("NSColorSpace is unavailable");
            }
            let mut converted = msg1(
                ns_color,
                selector(c"colorUsingColorSpace:"),
                msg0(spaces, selector(c"sRGBColorSpace")),
            );
            if converted.is_null() {
                converted = msg1(
                    ns_color,
                    selector(c"colorUsingColorSpace:"),
                    msg0(spaces, selector(c"deviceRGBColorSpace")),
                );
            }
            if converted.is_null() {
                anyhow::bail!("failed to convert the sampled color to sRGB");
            }
            let mut red = 0.0_f64;
            let mut green = 0.0_f64;
            let mut blue = 0.0_f64;
            let mut alpha = 0.0_f64;
            msg_rgba(
                converted,
                selector(c"getRed:green:blue:alpha:"),
                &mut red,
                &mut green,
                &mut blue,
                &mut alpha,
            );
            let _ = alpha;
            Ok(super::srgb_components_to_hex(red, green, blue))
        }
    }

    fn send_result(context: &SamplerContext, result: anyhow::Result<Option<String>>) {
        let sender = context
            .sender
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take();
        if let Some(sender) = sender {
            let _ = sender.send(result);
        }
    }

    unsafe fn fail(context: *mut SamplerContext, message: &str) {
        if context.is_null() {
            return;
        }
        unsafe {
            let context = Box::from_raw(context);
            release_object(context.sampler);
            send_result(&context, Err(anyhow::anyhow!("{message}")));
        }
    }

    unsafe fn release_object(object: *mut c_void) {
        if object.is_null() {
            return;
        }
        unsafe { msg_void0(object, selector(c"release")) }
    }

    unsafe fn selector(name: &std::ffi::CStr) -> *const c_void {
        unsafe { sel_registerName(name.as_ptr()) }
    }

    unsafe fn msg0(recv: *mut c_void, sel: *const c_void) -> *mut c_void {
        if recv.is_null() {
            return std::ptr::null_mut();
        }
        unsafe {
            type Msg = unsafe extern "C" fn(*mut c_void, *const c_void) -> *mut c_void;
            let msg: Msg = std::mem::transmute(objc_msgSend as *const ());
            msg(recv, sel)
        }
    }

    unsafe fn msg1(recv: *mut c_void, sel: *const c_void, arg: *mut c_void) -> *mut c_void {
        if recv.is_null() {
            return std::ptr::null_mut();
        }
        unsafe {
            type Msg = unsafe extern "C" fn(*mut c_void, *const c_void, *mut c_void) -> *mut c_void;
            let msg: Msg = std::mem::transmute(objc_msgSend as *const ());
            msg(recv, sel, arg)
        }
    }

    unsafe fn msg_void0(recv: *mut c_void, sel: *const c_void) {
        if recv.is_null() {
            return;
        }
        unsafe {
            type Msg = unsafe extern "C" fn(*mut c_void, *const c_void);
            let msg: Msg = std::mem::transmute(objc_msgSend as *const ());
            msg(recv, sel);
        }
    }

    unsafe fn msg_void1(recv: *mut c_void, sel: *const c_void, arg: *mut c_void) {
        if recv.is_null() {
            return;
        }
        unsafe {
            type Msg = unsafe extern "C" fn(*mut c_void, *const c_void, *mut c_void);
            let msg: Msg = std::mem::transmute(objc_msgSend as *const ());
            msg(recv, sel, arg);
        }
    }

    unsafe fn msg_rgba(
        recv: *mut c_void,
        sel: *const c_void,
        red: *mut f64,
        green: *mut f64,
        blue: *mut f64,
        alpha: *mut f64,
    ) {
        if recv.is_null() {
            return;
        }
        unsafe {
            type Msg = unsafe extern "C" fn(
                *mut c_void,
                *const c_void,
                *mut f64,
                *mut f64,
                *mut f64,
                *mut f64,
            );
            let msg: Msg = std::mem::transmute(objc_msgSend as *const ());
            msg(recv, sel, red, green, blue, alpha);
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn block_copy_transfers_context_and_dispose_drops_it_once() {
            let (sender, mut receiver) = oneshot::channel::<anyhow::Result<Option<String>>>();
            let context = Box::new(SamplerContext {
                sender: Mutex::new(Some(sender)),
                sampler: std::ptr::null_mut(),
            });
            let mut stack = SamplerBlock {
                isa: std::ptr::addr_of!(_NSConcreteStackBlock).cast_mut(),
                flags: BLOCK_HAS_COPY_DISPOSE,
                reserved: 0,
                invoke: invoke_pick,
                descriptor: &BLOCK_DESCRIPTOR,
                context: Box::into_raw(context),
            };
            let copied = unsafe { _Block_copy(std::ptr::addr_of_mut!(stack).cast()) };
            assert!(!copied.is_null());
            assert!(
                stack.context.is_null(),
                "copy helper must move the context onto the heap block"
            );
            unsafe { _Block_release(copied) };
            match receiver.try_recv() {
                Err(tokio::sync::oneshot::error::TryRecvError::Closed) => {}
                other => panic!("sampler context was not disposed: {other:?}"),
            }
        }

        #[test]
        fn null_color_handler_reports_cancel_without_leaking() {
            let (sender, mut receiver) = oneshot::channel::<anyhow::Result<Option<String>>>();
            let context = Box::new(SamplerContext {
                sender: Mutex::new(Some(sender)),
                sampler: std::ptr::null_mut(),
            });
            let mut block = SamplerBlock {
                isa: std::ptr::addr_of!(_NSConcreteStackBlock).cast_mut(),
                flags: BLOCK_HAS_COPY_DISPOSE,
                reserved: 0,
                invoke: invoke_pick,
                descriptor: &BLOCK_DESCRIPTOR,
                context: Box::into_raw(context),
            };
            unsafe { invoke_pick(&mut block, std::ptr::null_mut()) };
            match receiver.try_recv() {
                Ok(Ok(None)) => {}
                other => panic!("unexpected sampler result: {other:?}"),
            }
            unsafe { dispose_block(std::ptr::addr_of_mut!(block).cast()) };
            assert!(block.context.is_null());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ctx(trigger: Option<&str>, terms: &str) -> QueryContext {
        QueryContext {
            generation: 1,
            raw_query: match trigger {
                Some(trigger) if terms.is_empty() => trigger.to_owned(),
                Some(trigger) => format!("{trigger} {terms}"),
                None => terms.to_owned(),
            },
            trigger: trigger.map(str::to_owned),
            terms: terms.to_owned(),
            limit: 50,
        }
    }

    fn channel_delta(left: Rgba, right: Rgba) -> i16 {
        (i16::from(left.r) - i16::from(right.r))
            .abs()
            .max((i16::from(left.g) - i16::from(right.g)).abs())
            .max((i16::from(left.b) - i16::from(right.b)).abs())
    }

    #[test]
    fn parses_hex_rgb_hsl_and_oklch_literals() {
        let blue = parse_color("#006CEC").unwrap();
        assert_eq!((blue.r, blue.g, blue.b, blue.a), (0, 108, 236, 255));
        assert_eq!(parse_color("#006cec").unwrap().r, 0);
        assert_eq!(parse_color("#fff").unwrap().r, 255);
        assert_eq!(format_hex(&parse_color("#fff").unwrap()), "#FFFFFF");
        let alpha = parse_color("#006cec80").unwrap();
        assert_eq!(alpha.a, 0x80);
        assert_eq!(format_hex(&alpha), "#006CEC80");
        assert_eq!(opaque_hex(&alpha), "#006CEC");

        assert_eq!(
            (
                parse_color("rgb(0, 108, 236)").unwrap().r,
                parse_color("rgb(0, 108, 236)").unwrap().g,
                parse_color("rgb(0, 108, 236)").unwrap().b
            ),
            (0, 108, 236)
        );
        assert_eq!(parse_color("rgba(0, 108, 236, 0.5)").unwrap().a, 128);
        assert_eq!(parse_color("rgb(0 108 236 / 50%)").unwrap().a, 128);
        assert_eq!(parse_color("RGB(0%, 0%, 100%)").unwrap().b, 255);
        assert!(parse_color("hsl(213, 100%, 46%)").is_some());
        assert!(parse_color("hsl(213 100% 46% / 0.5)").is_some());
        assert!(parse_color("hsla(213, 100%, 46%, 0.5)").is_some());
        let oklch = parse_color("oklch(0.5594 0.2105 258.36)").unwrap();
        assert_eq!((oklch.r, oklch.g, oklch.b), (0, 108, 236));
        assert!(parse_color("oklch(55.94% 0.2105 258.36 / 0.5)").is_some());
        assert!(parse_color("  #006cec  ").is_some());
    }

    #[test]
    fn rejects_non_colors_and_out_of_range_literals() {
        for sample in [
            "hello",
            "123",
            "blueness",
            "fff",
            "cafe",
            "bad",
            "bed",
            "beef",
            "#",
            "#12",
            "#006ceg",
            "#006cec80ff",
            "#006cec trailing",
            "rgb(0, 108, 999)",
            "rgb(0, 108, 236, 2)",
            "rgb(0, 108, -1)",
            "rgba(0, 108, 236, 50)",
            "rgb(0, 108, 236) trailing",
            "hsl(212, 100, 46)",
            "hsl(212, 140%, 46%)",
            "oklch(0.55, 0.21, 255)",
            "oklch(1.2 0.2 10)",
            "oklch(0.55 0.21 255 extra)",
            "not rgb(0, 0, 0)",
        ] {
            assert!(parse_color(sample).is_none(), "{sample}");
            assert!(!looks_like_color(sample), "{sample}");
        }
    }

    #[test]
    fn round_trips_within_one_channel_and_formats_spark_blue() {
        for sample in [
            "#000000", "#FFFFFF", "#006CEC", "#FF00AA", "#808080", "#10B981",
        ] {
            let color = parse_color(sample).unwrap();
            let (lightness, chroma, hue) = oklch_components(&color);
            let back = oklch_to_rgba(lightness, chroma, hue, 1.0);
            assert!(
                channel_delta(color, back) <= 1,
                "{sample} oklch -> {} {} {}",
                back.r,
                back.g,
                back.b
            );
            let (hue, saturation, lightness) = hsl_components(&color);
            let back = hsl_to_rgba(hue, saturation, lightness, 1.0);
            assert!(
                channel_delta(color, back) <= 1,
                "{sample} hsl -> {} {} {}",
                back.r,
                back.g,
                back.b
            );
            let via_rgb = parse_color(&format_rgb(&color)).unwrap();
            assert_eq!(
                (via_rgb.r, via_rgb.g, via_rgb.b),
                (color.r, color.g, color.b)
            );
            let via_hex = parse_color(&format_hex(&color)).unwrap();
            assert_eq!(
                (via_hex.r, via_hex.g, via_hex.b),
                (color.r, color.g, color.b)
            );
        }

        let blue = parse_color("#006CEC").unwrap();
        assert_eq!(format_hex(&blue), "#006CEC");
        assert_eq!(format_rgb(&blue), "rgb(0, 108, 236)");
        assert_eq!(format_hsl(&blue), "hsl(213, 100%, 46%)");
        assert_eq!(format_oklch(&blue), "oklch(0.5594 0.2105 258.36)");
        assert_eq!(format_gpui(&blue), "rgb_u8(0, 108, 236)");
        assert_eq!(nearest_tailwind_name(&blue), "blue-600");
        let parsed = parse_color(&format_oklch(&blue)).unwrap();
        assert_eq!((parsed.r, parsed.g, parsed.b), (0, 108, 236));
        let hsl = parse_color(&format_hsl(&blue)).unwrap();
        assert!(channel_delta(blue, hsl) <= 2);

        let translucent = parse_color("rgba(0, 108, 236, 0.5)").unwrap();
        assert_eq!(format_hex(&translucent), "#006CEC80");
        assert_eq!(format_rgb(&translucent), "rgba(0, 108, 236, 0.5)");
        assert_eq!(format_gpui(&translucent), "rgba_u8(0, 108, 236, 128)");
        assert_eq!(TAILWIND.len(), 244);
        assert!(TAILWIND.contains(&("blue-600", 0x2563EB)));
        assert!(TAILWIND.contains(&("black", 0x000000)));
        assert!(TAILWIND.contains(&("white", 0xFFFFFF)));
    }

    #[tokio::test]
    async fn global_literals_convert_and_plain_text_does_not() {
        let plugin = ColorConverterPlugin::new();
        let items = plugin
            .run_query(&ctx(None, "#006cec"), &CancellationToken::new())
            .await;
        assert_eq!(items.len(), 6);
        assert!(
            items
                .iter()
                .all(|item| item.badge.as_deref() == Some("#006CEC"))
        );
        assert!(
            items
                .iter()
                .all(|item| item.preview_text.as_deref() == Some("#006CEC"))
        );
        assert_eq!(items[0].title, "#006CEC");
        assert_eq!(items[0].subtitle, "HEX");
        assert!(
            items
                .iter()
                .any(|item| item.subtitle == "Tailwind" && item.title == "blue-600")
        );
        assert!(items.iter().any(|item| item.title == "rgb_u8(0, 108, 236)"));
        assert!(items[0].score > items[5].score);

        assert!(
            plugin
                .run_query(&ctx(None, "hello"), &CancellationToken::new())
                .await
                .is_empty()
        );
        assert!(
            plugin
                .run_query(&ctx(None, "256"), &CancellationToken::new())
                .await
                .is_empty()
        );

        let hinted = plugin
            .run_query(&ctx(Some("color"), ""), &CancellationToken::new())
            .await;
        assert_eq!(hinted.len(), 2);
        assert_eq!(hinted[0].title, "Enter a color");
        assert_eq!(hinted[1].title, "Pick Color from Screen");
        assert!(hinted[0].score >= hinted[1].score);
        let invalid = plugin
            .run_query(&ctx(Some("color"), "nope"), &CancellationToken::new())
            .await;
        assert_eq!(invalid.len(), 1);
        assert_eq!(invalid[0].title, "Not a color");

        let err = plugin
            .run_execute("copy", "", &CancellationToken::new())
            .await
            .unwrap_err();
        assert!(err.to_string().contains("unsupported color action"));
    }

    #[test]
    fn css_named_colors_cover_level4_and_transparent() {
        let names: Vec<&str> = CSS_NAMED.iter().map(|(name, _, _)| *name).collect();
        let mut sorted = names.clone();
        sorted.sort_unstable();
        assert_eq!(names, sorted, "named color table must stay sorted");
        assert_eq!(names.len(), 149);
        assert_eq!(
            names.iter().filter(|name| **name != "transparent").count(),
            148
        );
        assert_eq!(format_hex(&parse_color("white").unwrap()), "#FFFFFF");
        assert_eq!(format_hex(&parse_color("GRAY").unwrap()), "#808080");
        assert_eq!(format_hex(&parse_color("grey").unwrap()), "#808080");
        assert_eq!(
            format_hex(&parse_color("rebeccapurple").unwrap()),
            "#663399"
        );
        let transparent = parse_color("transparent").unwrap();
        assert_eq!(
            (transparent.r, transparent.g, transparent.b, transparent.a),
            (0, 0, 0, 0)
        );
        assert!(looks_like_color("white"));
        assert!(looks_like_color("gray"));
        assert!(looks_like_color("grey"));
        assert!(!looks_like_color("fff"));
        assert!(!looks_like_color("cafe"));
        assert!(!looks_like_color("bad"));
        assert!(parse_color_with_mode("fff", true).is_some());
        assert!(parse_color_with_mode("006cec", true).is_some());
        assert!(parse_color("fff").is_none());
        assert_eq!(format_hex(&parse_color("0xfff").unwrap()), "#FFFFFF");
        assert_eq!(format_hex(&parse_color("0XFFFFFF").unwrap()), "#FFFFFF");
        assert_eq!(format_hex(&parse_color("0x006cec").unwrap()), "#006CEC");
        assert_eq!(format_hex(&parse_color("0x006cec80").unwrap()), "#006CEC80");
    }

    #[tokio::test]
    async fn named_hex_prefixes_and_usage_hint_complete_the_query() {
        let plugin = ColorConverterPlugin::new();
        for (sample, hex) in [
            ("white", "#FFFFFF"),
            ("gray", "#808080"),
            ("grey", "#808080"),
            ("rebeccapurple", "#663399"),
            ("transparent", "#000000"),
            ("0xfff", "#FFFFFF"),
            ("0XFFFFFF", "#FFFFFF"),
            ("0x006cec", "#006CEC"),
            ("0x006cec80", "#006CEC"),
        ] {
            for trigger in [None, Some("color")] {
                let items = plugin
                    .run_query(&ctx(trigger, sample), &CancellationToken::new())
                    .await;
                assert_eq!(items.len(), 6, "{trigger:?} {sample}");
                assert_eq!(items[0].badge.as_deref(), Some(hex), "{sample}");
                assert!(matches!(
                    &items[0].primary_action,
                    ItemAction::CopyText { text } if text.starts_with('#')
                ));
            }
        }
        let global_white = plugin
            .run_query(&ctx(None, "white"), &CancellationToken::new())
            .await;
        assert!(global_white[0].score < 8_000);
        assert!(global_white[0].score > LITERAL_SCORE);
        let inside_white = plugin
            .run_query(&ctx(Some("color"), "white"), &CancellationToken::new())
            .await;
        assert_eq!(inside_white[0].score, LITERAL_SCORE);

        for sample in ["fff", "006cec", "cafe", "bad"] {
            assert!(
                plugin
                    .run_query(&ctx(None, sample), &CancellationToken::new())
                    .await
                    .is_empty(),
                "{sample}"
            );
        }
        let bare = plugin
            .run_query(&ctx(Some("color"), "fff"), &CancellationToken::new())
            .await;
        assert_eq!(bare[0].badge.as_deref(), Some("#FFFFFF"));
        let bare_long = plugin
            .run_query(&ctx(Some("color"), "006cec"), &CancellationToken::new())
            .await;
        assert_eq!(bare_long[0].badge.as_deref(), Some("#006CEC"));

        let whi = plugin
            .run_query(&ctx(Some("color"), "whi"), &CancellationToken::new())
            .await;
        assert!(whi.len() <= 8 && !whi.is_empty());
        assert!(
            whi.iter()
                .any(|item| item.title == "white" && item.badge.as_deref() == Some("#FFFFFF"))
        );
        assert!(whi.iter().any(|item| item.title == "whitesmoke"));
        assert!(whi.iter().all(|item| {
            item.badge
                .as_deref()
                .is_some_and(|badge| badge.starts_with('#'))
        }));

        let gra = plugin
            .run_query(&ctx(Some("color"), "gra"), &CancellationToken::new())
            .await;
        assert!(
            gra.iter()
                .any(|item| item.title == "gray" && item.badge.as_deref() == Some("#808080"))
        );
        assert!(
            gra.iter()
                .any(|item| item.title == "grey" && item.badge.as_deref() == Some("#808080"))
        );
        assert!(gra.len() <= 8);

        let hinted = plugin
            .run_query(&ctx(Some("color"), ""), &CancellationToken::new())
            .await;
        assert_eq!(hinted[0].id, "color-converter:hint:usage");
        assert!(hinted[0].subtitle.contains("0xhex"));
        assert!(hinted[0].subtitle.contains("white/gray"));
        assert!(matches!(
            &hinted[0].primary_action,
            ItemAction::CompleteQuery { query } if query == "color "
        ));
    }

    fn assert_screen_pick(item: &SearchItem) {
        assert_eq!(item.id, "color-converter:action:pick-screen");
        assert_eq!(item.title, "Pick Color from Screen");
        assert_eq!(
            item.subtitle,
            "Open native eyedropper loupe, copy #HEX, and inspect all formats"
        );
        assert_eq!(item.icon_key, "palette");
        assert_eq!(item.badge.as_deref(), Some("Eyedropper"));
        assert_eq!(item.kind, ItemKind::Plugin);
        assert!(matches!(
            &item.primary_action,
            ItemAction::ExecutePlugin {
                plugin_id,
                action_id,
                payload,
            } if plugin_id == "color-converter"
                && action_id == "pick-screen"
                && payload.is_empty()
        ));
    }

    #[test]
    fn eyedropper_keywords_match_globally_without_stealing_plain_text() {
        for sample in [
            "拾色",
            "拾色器",
            "取色",
            "取色器",
            "吸管",
            "屏幕取色",
            "eyedropper",
            "Eyedropper",
            "  color picker  ",
            "pick color",
            "PICK COLOR",
        ] {
            assert!(looks_like_color(sample), "{sample}");
        }
        for sample in ["hello", "pick", "picker", "fff", "nope", "蓝色"] {
            assert!(!looks_like_color(sample), "{sample}");
        }
    }

    #[tokio::test]
    async fn screen_eyedropper_is_offered_globally_and_inside_color() {
        let plugin = ColorConverterPlugin::new();
        let cancel = CancellationToken::new();
        for sample in [
            "拾色",
            "拾色器",
            "取色",
            "取色器",
            "吸管",
            "屏幕取色",
            "eyedropper",
            "color picker",
            "pick color",
        ] {
            let items = plugin.run_query(&ctx(None, sample), &cancel).await;
            assert_eq!(items.len(), 1, "{sample}");
            assert_screen_pick(&items[0]);
        }
        for sample in [
            "pick",
            "picker",
            "eyedropper",
            "拾色",
            "取色",
            "取色器",
            "吸管",
            "屏幕取色",
            "color picker",
            "pick color",
        ] {
            let items = plugin.run_query(&ctx(Some("color"), sample), &cancel).await;
            assert_eq!(items[0].title, "Pick Color from Screen", "{sample}");
            assert_screen_pick(&items[0]);
        }
        let empty = plugin.run_query(&ctx(Some("color"), ""), &cancel).await;
        assert!(empty.len() >= 2);
        assert!(matches!(
            &empty[0].primary_action,
            ItemAction::CompleteQuery { query } if query == "color "
        ));
        assert_eq!(empty[0].id, "color-converter:hint:usage");
        assert_screen_pick(&empty[1]);
        assert!(empty[0].score >= empty[1].score);
    }

    #[test]
    fn srgb_components_to_hex_clamps_and_rounds() {
        assert_eq!(srgb_components_to_hex(0.0, 0.0, 0.0), "#000000");
        assert_eq!(srgb_components_to_hex(1.0, 1.0, 1.0), "#FFFFFF");
        assert_eq!(srgb_components_to_hex(-0.4, 1.4, 0.5), "#00FF80");
        assert_eq!(
            srgb_components_to_hex(f64::NAN, f64::INFINITY, f64::NEG_INFINITY),
            "#00FF00"
        );
        assert_eq!(
            srgb_components_to_hex(56.0 / 255.0, 189.0 / 255.0, 248.0 / 255.0),
            "#38BDF8"
        );
        assert_eq!(
            srgb_components_to_hex(127.5 / 255.0, 0.0, 1.0 / 255.0),
            "#800001"
        );
        assert_eq!(srgb_components_to_hex(254.4 / 255.0, 0.0, 0.0), "#FE0000");
    }

    #[test]
    fn linux_picker_output_parses_hex_and_rgb() {
        assert_eq!(
            picker_parse::parse_picker_output("#38bdf8").as_deref(),
            Some("#38BDF8")
        );
        assert_eq!(
            picker_parse::parse_picker_output("rgb(56, 189, 248)").as_deref(),
            Some("#38BDF8")
        );
        assert_eq!(
            picker_parse::parse_picker_output("rgb(56,189,248)\n").as_deref(),
            Some("#38BDF8")
        );
        assert_eq!(
            picker_parse::parse_picker_output("rgba(56, 189, 248, 1)").as_deref(),
            Some("#38BDF8")
        );
        assert_eq!(
            picker_parse::parse_picker_output("  #38BDF8  ").as_deref(),
            Some("#38BDF8")
        );
        assert!(picker_parse::parse_picker_output("").is_none());
        assert!(picker_parse::parse_picker_output("nope").is_none());
        assert!(picker_parse::parse_picker_output("rgb(56, 189, 999)").is_none());
    }

    #[test]
    fn sampled_hex_copies_formats_and_cancel_stays_open() {
        assert_eq!(
            outcome_for_sampled_color(Some("#38BDF8".to_owned())),
            PluginActionOutcome {
                close_launcher: false,
                toast: Some("Picked #38BDF8 · copied to clipboard".to_owned()),
                copy_text: Some("#38BDF8".to_owned()),
                open_url: None,
                replace_query: Some("color #38BDF8".to_owned()),

                refresh_results: false,
            }
        );
        assert_eq!(
            outcome_for_sampled_color(None),
            PluginActionOutcome {
                close_launcher: false,
                toast: Some("Color picking cancelled".to_owned()),
                copy_text: None,
                open_url: None,
                replace_query: None,

                refresh_results: false,
            }
        );
    }

    #[tokio::test]
    async fn cancelling_screen_pick_returns_without_sampling() {
        let plugin = ColorConverterPlugin::new();
        let cancel = CancellationToken::new();
        cancel.cancel();
        let outcome = plugin
            .run_execute("pick-screen", "", &cancel)
            .await
            .expect("cancelled pick");
        assert_eq!(
            outcome,
            PluginActionOutcome {
                close_launcher: false,
                toast: Some("Color picking cancelled".to_owned()),
                copy_text: None,
                open_url: None,
                replace_query: None,

                refresh_results: false,
            }
        );
    }
}
