use spark_plugin_guest::{ActionKind, HostApi, QueryInput};

use super::convert::{format_hex, format_hsl, format_oklch, format_rgb};
use super::items::{execute_with, query_with};
use super::names::css_named_color;
use super::parse::{from_alpha, from_bytes, normalize_hex, parse_color_with_mode};
use super::wcag::{contrast_ratio, relative_luminance, wcag_large_level, wcag_level};

struct Host {
    canceled: bool,
    picked: Result<Option<String>, String>,
}

impl HostApi for Host {
    fn is_canceled(&self) -> bool {
        self.canceled
    }

    fn pick_screen_color(&self) -> Result<Option<String>, String> {
        self.picked.clone()
    }
}

fn input(trigger: Option<&str>, terms: &str) -> QueryInput {
    QueryInput {
        raw_query: match trigger {
            Some(trigger) if terms.is_empty() => trigger.to_owned(),
            Some(trigger) => format!("{trigger} {terms}"),
            None => terms.to_owned(),
        },
        trigger: trigger.map(str::to_owned),
        terms: terms.to_owned(),
        limit: 20,
    }
}

fn host() -> Host {
    Host {
        canceled: false,
        picked: Ok(None),
    }
}

#[test]
fn named_hex_prefixes_and_swatch_badges() {
    let white = css_named_color("white").unwrap();
    assert_eq!((white.r, white.g, white.b), (255, 255, 255));
    assert_eq!(
        css_named_color("grey").unwrap().r,
        css_named_color("gray").unwrap().r
    );
    let purple = parse_color_with_mode("rebeccapurple", false, css_named_color).unwrap();
    assert_eq!((purple.r, purple.g, purple.b), (0x66, 0x33, 0x99));
    let transparent = css_named_color("transparent").unwrap();
    assert_eq!(transparent.a, 0);
    assert_eq!(normalize_hex("0x00aaff").as_deref(), Some("#00AAFF"));

    let short = query_with(&host(), &input(Some("color"), "#fff")).unwrap();
    assert_eq!(short[0].title, "#FFFFFF");
    assert_eq!(short[0].icon_key, "palette");
    assert_eq!(short[0].badge.as_deref(), Some("#FFFFFF"));

    let prefixed = query_with(&host(), &input(Some("color"), "0xfff")).unwrap();
    assert_eq!(prefixed[0].title, "#FFFFFF");

    let bare = query_with(&host(), &input(Some("color"), "fff")).unwrap();
    assert_eq!(bare[0].badge.as_deref(), Some("#FFFFFF"));
    assert!(query_with(&host(), &input(None, "fff")).unwrap().is_empty());

    let suggestions = query_with(&host(), &input(Some("color"), "whi")).unwrap();
    assert!(suggestions.iter().any(|item| item.title == "white"));
    assert!(suggestions.iter().any(|item| item.title == "whitesmoke"));
    assert_eq!(suggestions[0].icon_key, "palette");
    assert!(suggestions[0].badge.as_deref().unwrap().starts_with('#'));
}

#[test]
fn eyedropper_uses_host_picker_and_normalizes_linux_rgb_output() {
    let items = query_with(&host(), &input(Some("color"), "eyedropper")).unwrap();
    assert_eq!(items[0].primary_action.id, "pick-screen");
    assert_eq!(items[0].primary_action.kind, ActionKind::PluginExecute);
    let global = query_with(&host(), &input(None, "拾色器")).unwrap();
    assert_eq!(global[0].title, "Pick Color from Screen");

    let host_hex = Host {
        canceled: false,
        picked: Ok(Some("#0af".into())),
    };
    let outcome = execute_with(&host_hex, "pick-screen", "").unwrap();
    assert_eq!(outcome.copy_text.as_deref(), Some("#00AAFF"));
    assert_eq!(outcome.replace_query.as_deref(), Some("color #00AAFF"));
    assert!(!outcome.close_launcher);

    // Linux portal/zenity pickers often emit `rgb(...)` strings rather than `#hex`.
    let host_rgb = Host {
        canceled: false,
        picked: Ok(Some("rgb(255, 0, 128)".into())),
    };
    let rgb_outcome = execute_with(&host_rgb, "pick-screen", "").unwrap();
    assert_eq!(rgb_outcome.copy_text.as_deref(), Some("#FF0080"));
    assert_eq!(rgb_outcome.replace_query.as_deref(), Some("color #FF0080"));

    let host_empty = Host {
        canceled: false,
        picked: Ok(Some("   ".into())),
    };
    let empty_outcome = execute_with(&host_empty, "pick-screen", "").unwrap();
    assert_eq!(
        empty_outcome.toast.as_deref(),
        Some("Color picking cancelled")
    );
    assert!(empty_outcome.copy_text.is_none());

    let host_none = Host {
        canceled: false,
        picked: Ok(None),
    };
    let cancelled = execute_with(&host_none, "pick-screen", "").unwrap();
    assert_eq!(cancelled.toast.as_deref(), Some("Color picking cancelled"));
}

#[test]
fn rgb_round_trip_and_cancel() {
    let items = query_with(&host(), &input(Some("color"), "rgb(255, 0, 0)")).unwrap();
    assert_eq!(items[0].title, "#FF0000");
    assert!(items[1].title.starts_with("rgb("));
    let host = Host {
        canceled: true,
        picked: Ok(Some("#fff".into())),
    };
    assert!(
        query_with(&host, &input(Some("color"), "white"))
            .unwrap()
            .is_empty()
    );
    assert!(execute_with(&host, "pick-screen", "").is_err());
}

#[test]
fn parses_css_color4_angles_percentage_chroma_and_none_keywords() {
    let from_rad =
        parse_color_with_mode("hsl(3.141592653589793rad 100% 50%)", false, css_named_color)
            .unwrap();
    assert_eq!((from_rad.r, from_rad.g, from_rad.b), (0, 255, 255));

    let from_grad =
        parse_color_with_mode("hsl(200grad, 100%, 50%)", false, css_named_color).unwrap();
    assert_eq!((from_grad.r, from_grad.g, from_grad.b), (0, 255, 255));

    let from_turn =
        parse_color_with_mode("hsl(-0.5turn 100% 50% / 50%)", false, css_named_color).unwrap();
    assert_eq!((from_turn.r, from_turn.g, from_turn.b), (0, 255, 255));
    assert_eq!(format_rgb(&from_turn), "rgba(0, 255, 255, 0.5)");
    assert_eq!(format_hsl(&from_turn), "hsla(180, 100%, 50%, 0.5)");

    // Percentage chroma in CSS Color 4 maps 100% -> 0.4, and DevTools uses `none` for achromatic hue.
    let pct_oklch =
        parse_color_with_mode("oklch(62.8% 64.4% 29.23deg)", false, css_named_color).unwrap();
    assert!(pct_oklch.r > 240 && pct_oklch.g < 40 && pct_oklch.b < 40);

    let devtools_white = parse_color_with_mode("oklch(1 0 none)", false, css_named_color).unwrap();
    assert_eq!(format_hex(&devtools_white), "#FFFFFF");
    assert!(format_oklch(&devtools_white).starts_with("oklch(1.0000 0.0000"));

    // Mixed comma + slash syntax is invalid per CSS Color 4.
    assert!(parse_color_with_mode("rgb(255, 0, 0 / 0.5)", false, css_named_color).is_none());
    assert!(parse_color_with_mode("hsl(120, 100%, 50% / 0.5)", false, css_named_color).is_none());
}

#[test]
fn wcag_contrast_handles_opaque_translucent_and_pair_queries() {
    let white = from_bytes(255, 255, 255, 255);
    let black = from_bytes(0, 0, 0, 255);
    assert!((relative_luminance(&white) - 1.0).abs() < 1e-6);
    assert!(relative_luminance(&black).abs() < 1e-6);

    let bw = contrast_ratio(&black, &white);
    assert!((bw - 21.0).abs() < 1e-4);
    assert_eq!(wcag_level(bw), "AAA");
    assert_eq!(wcag_large_level(bw), "AAA");

    // Transparent black over white composites to white (1.00:1 Fail, NOT 21:1).
    let transparent = from_alpha(0, 0, 0, 0.0);
    let trans_on_white = contrast_ratio(&transparent, &white);
    assert!((trans_on_white - 1.0).abs() < 1e-6);
    assert_eq!(wcag_level(trans_on_white), "Fail");
    let trans_on_black = contrast_ratio(&transparent, &black);
    assert!((trans_on_black - 1.0).abs() < 1e-6);

    // Pair comparison query in both triggered and global modes.
    let pair = query_with(&host(), &input(Some("color"), "#1e293b vs #ffffff")).unwrap();
    assert_eq!(pair[0].id, "color-picker:wcag-pair");
    assert!(pair[0].title.contains("AAA"));
    assert!(
        pair[0]
            .preview_text
            .as_deref()
            .unwrap()
            .contains("Normal Text:")
    );

    let global_pair = query_with(&host(), &input(None, "rgb(0 0 0 / 50%) on #ffffff")).unwrap();
    assert_eq!(global_pair[0].id, "color-picker:wcag-pair");
    // 50% black over white is rgb(128, 128, 128), ~3.95:1 (AA Large).
    assert!(
        global_pair[0].title.contains("AA Large"),
        "{}",
        global_pair[0].title
    );

    // Single color query includes WCAG Contrast row and rich preview.
    let rows = query_with(&host(), &input(Some("color"), "#38bdf8")).unwrap();
    let wcag_row = rows
        .iter()
        .find(|item| item.id == "color-picker:wcag")
        .unwrap();
    assert!(wcag_row.title.contains("On White") && wcag_row.title.contains("On Black"));
    assert!(
        rows[0]
            .preview_text
            .as_deref()
            .unwrap()
            .contains("WCAG vs White")
    );
}
