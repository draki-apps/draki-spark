//! WCAG 2.1 relative luminance and contrast ratio calculation.

use super::convert::{
    channel_unit, format_hex, format_hsl, format_oklch, format_rgb, srgb_to_linear,
};
use super::parse::{Rgba, from_bytes};

const WHITE: Rgba = Rgba {
    r: 255,
    g: 255,
    b: 255,
    a: 255,
    alpha: 1.0,
};

const BLACK: Rgba = Rgba {
    r: 0,
    g: 0,
    b: 0,
    a: 255,
    alpha: 1.0,
};

pub fn composite_srgb(fg: &Rgba, bg: &Rgba) -> (f64, f64, f64) {
    let bg_a = bg.alpha.clamp(0.0, 1.0);
    let base_r = channel_unit(bg.r) * bg_a + (1.0 - bg_a);
    let base_g = channel_unit(bg.g) * bg_a + (1.0 - bg_a);
    let base_b = channel_unit(bg.b) * bg_a + (1.0 - bg_a);
    let fg_a = fg.alpha.clamp(0.0, 1.0);
    (
        channel_unit(fg.r) * fg_a + base_r * (1.0 - fg_a),
        channel_unit(fg.g) * fg_a + base_g * (1.0 - fg_a),
        channel_unit(fg.b) * fg_a + base_b * (1.0 - fg_a),
    )
}

pub fn relative_luminance(color: &Rgba) -> f64 {
    let (r, g, b) = if color.a == 255 {
        (
            channel_unit(color.r),
            channel_unit(color.g),
            channel_unit(color.b),
        )
    } else {
        composite_srgb(color, &WHITE)
    };
    luminance_from_srgb(r, g, b)
}

fn luminance_from_srgb(r: f64, g: f64, b: f64) -> f64 {
    0.2126 * srgb_to_linear(r) + 0.7152 * srgb_to_linear(g) + 0.0722 * srgb_to_linear(b)
}

/// Computes the WCAG 2.1 contrast ratio of `foreground` composited over `background`.
pub fn contrast_ratio(foreground: &Rgba, background: &Rgba) -> f64 {
    let (bg_r, bg_g, bg_b) = composite_srgb(background, &WHITE);
    let resolved_bg = from_bytes(
        (bg_r.clamp(0.0, 1.0) * 255.0).round() as u8,
        (bg_g.clamp(0.0, 1.0) * 255.0).round() as u8,
        (bg_b.clamp(0.0, 1.0) * 255.0).round() as u8,
        255,
    );
    let (fg_r, fg_g, fg_b) = composite_srgb(foreground, &resolved_bg);
    let lum_fg = luminance_from_srgb(fg_r, fg_g, fg_b);
    let lum_bg = luminance_from_srgb(bg_r, bg_g, bg_b);
    let lighter = lum_fg.max(lum_bg);
    let darker = lum_fg.min(lum_bg);
    (lighter + 0.05) / (darker + 0.05)
}

pub fn wcag_level(ratio: f64) -> &'static str {
    if ratio >= 7.0 {
        "AAA"
    } else if ratio >= 4.5 {
        "AA"
    } else if ratio >= 3.0 {
        "AA Large"
    } else {
        "Fail"
    }
}

pub fn wcag_large_level(ratio: f64) -> &'static str {
    if ratio >= 4.5 {
        "AAA"
    } else if ratio >= 3.0 {
        "AA"
    } else {
        "Fail"
    }
}

pub fn format_wcag_summary(color: &Rgba) -> String {
    let on_white = contrast_ratio(color, &WHITE);
    let on_black = contrast_ratio(color, &BLACK);
    format!(
        "On White {on_white:.2}:1 ({}) · On Black {on_black:.2}:1 ({})",
        wcag_level(on_white),
        wcag_level(on_black),
    )
}

pub fn color_preview_markdown(color: &Rgba) -> String {
    let on_white = contrast_ratio(color, &WHITE);
    let on_black = contrast_ratio(color, &BLACK);
    format!(
        "**HEX:** {}\n\
         **RGB:** {}\n\
         **HSL:** {}\n\
         **OKLCH:** {}\n\
         **Luminance:** {:.4}\n\
         **WCAG vs White (#FFFFFF):** {on_white:.2}:1 ({})\n\
         **WCAG vs Black (#000000):** {on_black:.2}:1 ({})",
        format_hex(color),
        format_rgb(color),
        format_hsl(color),
        format_oklch(color),
        relative_luminance(color),
        wcag_level(on_white),
        wcag_level(on_black),
    )
}

pub fn pair_preview_markdown(fg: &Rgba, bg: &Rgba, ratio: f64) -> String {
    format!(
        "**Foreground:** {} ({})\n\
         **Background:** {} ({})\n\
         **Contrast Ratio:** {ratio:.2}:1\n\
         **Normal Text:** {} (AA ≥ 4.5:1, AAA ≥ 7.0:1)\n\
         **Large Text:** {} (AA ≥ 3.0:1, AAA ≥ 4.5:1)",
        format_hex(fg),
        format_rgb(fg),
        format_hex(bg),
        format_rgb(bg),
        wcag_level(ratio),
        wcag_large_level(ratio),
    )
}

pub fn split_contrast_pair(input: &str) -> Option<(&str, &str)> {
    let bytes = input.as_bytes();
    let mut depth = 0usize;
    let mut index = 0usize;
    while index < bytes.len() {
        match bytes[index] {
            b'(' => depth += 1,
            b')' => depth = depth.saturating_sub(1),
            b' ' | b'\t' if depth == 0 => {
                let tail = &input[index..];
                for sep in [" vs ", " VS ", " Vs ", " on ", " ON ", " On "] {
                    if let Some(after) = tail.strip_prefix(sep) {
                        let left = input[..index].trim();
                        let right = after.trim();
                        if !left.is_empty() && !right.is_empty() {
                            return Some((left, right));
                        }
                    }
                }
            }
            _ => {}
        }
        index += 1;
    }
    None
}
