//! Query and eyedropper actions for the color picker.

use spark_plugin_guest::{
    ActionKind, ActionOutcome, HostApi, QueryInput, ResultItem, action_copy, action_exec,
    item_action,
};

use super::convert::{format_hex, format_hsl, format_oklch, format_rgb, opaque_hex};
use super::names::{css_named_color, named_prefix_matches};
use super::parse::{parse_color_with_mode, parse_hex_digits};

const USAGE: &str = "Use #hex, 0xhex, white/gray, rgb(...), hsl(...), or oklch(...)";
const PICK: &str = "pick-screen";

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

pub fn query_with(host: &impl HostApi, input: &QueryInput) -> Result<Vec<ResultItem>, String> {
    if host.is_canceled() {
        return Ok(Vec::new());
    }
    let trigger = input.trigger.as_deref().unwrap_or("");
    let triggered = trigger.eq_ignore_ascii_case("color");
    if !trigger.is_empty() && !triggered {
        return Ok(Vec::new());
    }
    let text = input.terms.trim();
    let items = if triggered {
        triggered_items(text)
    } else if text.is_empty() {
        Vec::new()
    } else if let Some(color) = parse_color(text, false) {
        let score = if css_named_color(text).is_some() {
            5_000
        } else {
            900
        };
        color_items(&color, score)
    } else if is_global_eyedropper(text) {
        vec![screen_pick_item(9_600)]
    } else {
        Vec::new()
    };
    Ok(limit(items, input.limit))
}

pub fn execute_with(
    host: &impl HostApi,
    action_id: &str,
    _payload: &str,
) -> Result<ActionOutcome, String> {
    if host.is_canceled() {
        return Err("cancelled".to_owned());
    }
    if action_id != PICK {
        return Err(format!("unsupported color action `{action_id}`"));
    }
    match host.pick_screen_color() {
        Ok(Some(raw)) => {
            let hex = normalize_picked(&raw).unwrap_or(raw);
            Ok(ActionOutcome {
                close_launcher: false,
                toast: Some(format!("Picked {hex} · copied to clipboard")),
                copy_text: Some(hex.clone()),
                open_url: None,
                replace_query: Some(format!("color {hex}")),
                refresh_results: false,
            })
        }
        Ok(None) => Ok(ActionOutcome {
            close_launcher: false,
            toast: Some("Color picking cancelled".to_owned()),
            copy_text: None,
            open_url: None,
            replace_query: None,
            refresh_results: false,
        }),
        Err(err) => Err(err),
    }
}

fn triggered_items(text: &str) -> Vec<ResultItem> {
    if text.is_empty() {
        return vec![usage_hint(), screen_pick_item(0)];
    }
    if is_screen_eyedropper(text) {
        return vec![screen_pick_item(9_600)];
    }
    if let Some(color) = parse_color(text, true) {
        return color_items(&color, 900);
    }
    let suggestions = suggestion_items(text);
    if suggestions.is_empty() {
        vec![hint("color-picker:hint:invalid", "Not a color", USAGE)]
    } else {
        suggestions
    }
}

fn parse_color(text: &str, allow_bare_hex: bool) -> Option<super::parse::Rgba> {
    parse_color_with_mode(text, allow_bare_hex, css_named_color)
}

fn color_items(color: &super::parse::Rgba, base: i64) -> Vec<ResultItem> {
    let swatch = opaque_hex(color);
    let rows = [
        ("hex", "HEX", format_hex(color)),
        ("rgb", "RGB", format_rgb(color)),
        ("hsl", "HSL", format_hsl(color)),
        ("oklch", "OKLCH", format_oklch(color)),
    ];
    rows.into_iter()
        .enumerate()
        .map(|(index, (key, subtitle, title))| {
            let mut row = blank(
                &format!("color-picker:{key}"),
                title.clone(),
                subtitle,
                Some(swatch.clone()),
                base - index as i64 * 10,
                action_copy(key, title),
            );
            row.preview_text = Some(swatch.clone());
            row
        })
        .collect()
}

fn suggestion_items(prefix: &str) -> Vec<ResultItem> {
    named_prefix_matches(prefix)
        .into_iter()
        .enumerate()
        .map(|(index, (name, color))| {
            let hex = format_hex(&color);
            let swatch = opaque_hex(&color);
            let mut row = blank(
                &format!("color-picker:suggest:{name}"),
                name.to_owned(),
                &hex.clone(),
                Some(hex.clone()),
                760 - index as i64 * 10,
                action_copy("copy", hex),
            );
            row.preview_text = Some(swatch);
            row.secondary_actions = vec![item_action(
                "complete",
                "Use this color",
                "",
                ActionKind::CompleteQuery,
                format!("color {name}"),
            )];
            row
        })
        .collect()
}

fn usage_hint() -> ResultItem {
    blank(
        "color-picker:hint:usage",
        "Enter a color".to_owned(),
        USAGE,
        Some("color ".to_owned()),
        1,
        item_action(
            "complete",
            "Complete",
            "Tab",
            ActionKind::CompleteQuery,
            "color ",
        ),
    )
}

fn screen_pick_item(score: i64) -> ResultItem {
    blank(
        "color-picker:action:pick-screen",
        "Pick Color from Screen".to_owned(),
        "Open native eyedropper loupe, copy #HEX, and inspect all formats",
        Some("Eyedropper".to_owned()),
        score,
        action_exec(PICK, "Pick", ""),
    )
}

fn hint(id: &str, title: &str, subtitle: &str) -> ResultItem {
    blank(
        id,
        title.to_owned(),
        subtitle,
        None,
        1,
        action_copy("copy", title),
    )
}

fn blank(
    id: &str,
    title: String,
    subtitle: &str,
    badge: Option<String>,
    score: i64,
    primary: spark_plugin_guest::ItemAction,
) -> ResultItem {
    ResultItem {
        id: id.to_owned(),
        title,
        subtitle: subtitle.to_owned(),
        icon_key: "palette".to_owned(),
        badge,
        path: None,
        preview_text: None,
        autocomplete: None,
        score,
        primary_action: primary,
        secondary_actions: Vec::new(),
        control: None,
    }
}

fn is_global_eyedropper(input: &str) -> bool {
    let folded = input.trim().to_ascii_lowercase();
    !folded.is_empty()
        && EYEDROPPER_KEYWORDS
            .iter()
            .any(|keyword| folded == *keyword || folded.contains(keyword))
}

fn is_screen_eyedropper(input: &str) -> bool {
    let folded = input.trim().to_ascii_lowercase();
    if folded.is_empty() {
        return false;
    }
    if is_global_eyedropper(&folded) {
        return true;
    }
    matches!(
        folded.as_str(),
        "pick" | "picker" | "color pick" | "eyedrop" | "loupe" | "sampler" | "screen picker"
    ) || folded.split_whitespace().any(|token| {
        matches!(
            token,
            "pick" | "picker" | "eyedropper" | "loupe" | "sampler" | "eyedrop"
        ) || token.contains('拾')
            || token.contains('取')
            || token.contains("吸管")
    })
}

fn normalize_picked(raw: &str) -> Option<String> {
    let trimmed = raw.trim().trim_matches('"').trim();
    let digits = trimmed
        .strip_prefix('#')
        .or_else(|| trimmed.strip_prefix("0x"))
        .or_else(|| trimmed.strip_prefix("0X"))
        .unwrap_or(trimmed);
    let color = parse_hex_digits(digits)?;
    Some(opaque_hex(&color))
}

fn limit(mut items: Vec<ResultItem>, limit: u32) -> Vec<ResultItem> {
    let limit = usize::try_from(limit).unwrap_or(usize::MAX);
    if limit > 0 && items.len() > limit {
        items.truncate(limit);
    }
    items
}
