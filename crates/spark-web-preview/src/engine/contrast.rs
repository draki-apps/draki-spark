use super::PreviewItem;
use super::color::{Rgb, parse_color, srgb_channel_linear};

pub(super) fn parse_contrast_pair(input: &str, allow_bare_hex: bool) -> Option<(Rgb, Rgb)> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return None;
    }
    let lower = trimmed.to_lowercase();
    for sep in [" vs. ", " vs ", " on ", " / "] {
        if let Some(pos) = lower.find(sep) {
            let left = trimmed.get(..pos)?.trim();
            let right = trimmed.get(pos + sep.len()..)?.trim();
            if left.is_empty() || right.is_empty() || (left.contains('(') && !left.contains(')')) {
                continue;
            }
            if let (Some(fg), Some(bg)) = (
                parse_color(left, allow_bare_hex),
                parse_color(right, allow_bare_hex),
            ) {
                return Some((fg, bg));
            }
        }
    }
    None
}

pub(super) fn relative_luminance(c: Rgb) -> f64 {
    0.2126 * srgb_channel_linear(c.r)
        + 0.7152 * srgb_channel_linear(c.g)
        + 0.0722 * srgb_channel_linear(c.b)
}

pub fn contrast_ratio_rgb(a: (u8, u8, u8), b: (u8, u8, u8)) -> f64 {
    contrast_ratio(
        Rgb {
            r: a.0,
            g: a.1,
            b: a.2,
        },
        Rgb {
            r: b.0,
            g: b.1,
            b: b.2,
        },
    )
}

pub(super) fn contrast_ratio(a: Rgb, b: Rgb) -> f64 {
    let la = relative_luminance(a);
    let lb = relative_luminance(b);
    let (lighter, darker) = if la >= lb { (la, lb) } else { (lb, la) };
    (lighter + 0.05) / (darker + 0.05)
}

pub(super) fn contrast_items(fg: Rgb, bg: Rgb, base_score: i64) -> Vec<PreviewItem> {
    let fg_hex = format!("#{:02X}{:02X}{:02X}", fg.r, fg.g, fg.b);
    let bg_hex = format!("#{:02X}{:02X}{:02X}", bg.r, bg.g, bg.b);
    let ratio = contrast_ratio(fg, bg);
    let ratio_label = format!("{ratio:.2}:1");

    let aa_normal = ratio >= 4.5;
    let aaa_normal = ratio >= 7.0;
    let aa_large = ratio >= 3.0;
    let aaa_large = ratio >= 4.5;
    let ui_gfx = ratio >= 3.0;

    let grade = if aaa_normal {
        "WCAG AAA Pass"
    } else if aa_normal {
        "WCAG AA Pass"
    } else if aa_large {
        "AA Large Only"
    } else {
        "WCAG Fail"
    };
    let badge = if aaa_normal {
        format!("AAA {ratio_label}")
    } else if aa_normal {
        format!("AA {ratio_label}")
    } else if aa_large {
        format!("Large {ratio_label}")
    } else {
        format!("Fail {ratio_label}")
    };

    let mark = |ok: bool| if ok { "PASS" } else { "FAIL" };
    let fg_lum = relative_luminance(fg);
    let bg_lum = relative_luminance(bg);
    let preview = format!(
        "WCAG 2.1 Contrast Audit: {fg_hex} on {bg_hex}\n\nContrast Ratio:  {ratio_label} ({grade})\nFG Luminance:    {fg_lum:.4} ({fg_hex})\nBG Luminance:    {bg_lum:.4} ({bg_hex})\n\nThresholds:\n  Normal Text AA  (>= 4.5:1):  {}\n  Normal Text AAA (>= 7.0:1):  {}\n  Large Text AA   (>= 3.0:1):  {}\n  Large Text AAA  (>= 4.5:1):  {}\n  UI & Graphics   (>= 3.0:1):  {}",
        mark(aa_normal),
        mark(aaa_normal),
        mark(aa_large),
        mark(aaa_large),
        mark(ui_gfx),
    );

    vec![
        PreviewItem {
            id: "color:contrast:ratio".to_string(),
            title: format!("{ratio_label} · {grade}"),
            subtitle: format!(
                "{fg_hex} vs {bg_hex} · AA {} · AAA {} · Large {}",
                mark(aa_normal),
                mark(aaa_normal),
                mark(aa_large)
            ),
            badge,
            icon_key: "palette".to_string(),
            swatch_hex: fg_hex.clone(),
            primary_action: "copy".to_string(),
            payload: ratio_label.clone(),
            copy_text: ratio_label,
            preview_title: format!("{fg_hex} vs {bg_hex}"),
            preview_subtitle: format!("WCAG 2.1 Contrast · {grade}"),
            preview_body: preview.clone(),
            preview_path: String::new(),
            control_kind: String::new(),
            control_key: String::new(),
            control_on: false,
            control_value: String::new(),
            choice_a: String::new(),
            choice_b: String::new(),
            choice_c: String::new(),
            score: base_score,
        },
        PreviewItem {
            id: "color:contrast:fg".to_string(),
            title: format!("Foreground · {fg_hex}"),
            subtitle: format!(
                "rgb({}, {}, {}) · Relative luminance {fg_lum:.4}",
                fg.r, fg.g, fg.b
            ),
            badge: "FG".to_string(),
            icon_key: "palette".to_string(),
            swatch_hex: fg_hex.clone(),
            primary_action: "copy".to_string(),
            payload: fg_hex.clone(),
            copy_text: fg_hex.clone(),
            preview_title: format!("Foreground {fg_hex}"),
            preview_subtitle: "Press Enter to copy HEX".to_string(),
            preview_body: preview.clone(),
            preview_path: String::new(),
            control_kind: String::new(),
            control_key: String::new(),
            control_on: false,
            control_value: String::new(),
            choice_a: String::new(),
            choice_b: String::new(),
            choice_c: String::new(),
            score: base_score - 10,
        },
        PreviewItem {
            id: "color:contrast:bg".to_string(),
            title: format!("Background · {bg_hex}"),
            subtitle: format!(
                "rgb({}, {}, {}) · Relative luminance {bg_lum:.4}",
                bg.r, bg.g, bg.b
            ),
            badge: "BG".to_string(),
            icon_key: "palette".to_string(),
            swatch_hex: bg_hex.clone(),
            primary_action: "copy".to_string(),
            payload: bg_hex.clone(),
            copy_text: bg_hex.clone(),
            preview_title: format!("Background {bg_hex}"),
            preview_subtitle: "Press Enter to copy HEX".to_string(),
            preview_body: preview,
            preview_path: String::new(),
            control_kind: String::new(),
            control_key: String::new(),
            control_on: false,
            control_value: String::new(),
            choice_a: String::new(),
            choice_b: String::new(),
            choice_c: String::new(),
            score: base_score - 20,
        },
    ]
}
