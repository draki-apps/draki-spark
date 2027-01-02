#[derive(Clone, Copy)]
pub(crate) struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

pub(crate) fn parse_color(input: &str) -> Result<Rgb, String> {
    let text = input.trim();
    if let Some(hex) = text.strip_prefix('#') {
        return parse_hex(hex);
    }
    if text.len() >= 5
        && text.is_ascii()
        && text.as_bytes()[..4].eq_ignore_ascii_case(b"rgb(")
        && let Some(inner) = text.get(4..text.len() - 1)
        && text.as_bytes()[text.len() - 1] == b')'
    {
        let mut parts = inner.split(',').map(str::trim);
        let (Some(r), Some(g), Some(b), None) =
            (parts.next(), parts.next(), parts.next(), parts.next())
        else {
            return Err("rgb() needs 3 components".into());
        };
        return Ok(Rgb {
            r: parse_channel(r)?,
            g: parse_channel(g)?,
            b: parse_channel(b)?,
        });
    }
    if text.bytes().all(|b| b.is_ascii_hexdigit()) && (text.len() == 3 || text.len() == 6) {
        return parse_hex(text);
    }
    Err("expected #RRGGBB or rgb(r, g, b)".into())
}

pub(crate) fn parse_hex(input: &str) -> Result<Rgb, String> {
    let bytes = input.as_bytes();
    let hex: [u8; 6] = match bytes {
        [r, g, b] if bytes.iter().all(u8::is_ascii_hexdigit) => [*r, *r, *g, *g, *b, *b],
        [r1, r2, g1, g2, b1, b2] if bytes.iter().all(u8::is_ascii_hexdigit) => {
            [*r1, *r2, *g1, *g2, *b1, *b2]
        }
        _ if input.len() != 3 && input.len() != 6 => {
            return Err("hex color must be #RGB or #RRGGBB".into());
        }
        _ => return Err("invalid hex digit".into()),
    };
    let hex_str = std::str::from_utf8(&hex).map_err(|_| "invalid hex".to_string())?;
    Ok(Rgb {
        r: u8::from_str_radix(&hex_str[0..2], 16).map_err(|_| "invalid hex".to_string())?,
        g: u8::from_str_radix(&hex_str[2..4], 16).map_err(|_| "invalid hex".to_string())?,
        b: u8::from_str_radix(&hex_str[4..6], 16).map_err(|_| "invalid hex".to_string())?,
    })
}

pub(crate) fn parse_channel(input: &str) -> Result<u8, String> {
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
