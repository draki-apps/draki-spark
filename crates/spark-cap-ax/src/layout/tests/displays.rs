use spark_plugin_sdk::macos_ax::{AxCallError, PlatformAccess};

use super::{assert_rect, left_screen, primary, right_screen};
use crate::layout::{
    WindowPreset, apply_window_preset, compute_preset_rect, geom, set_window_frame,
};
use crate::platform::window_platform_access;
use crate::types::AxRect;

fn centered() -> AxRect {
    AxRect {
        x: 480.0,
        y: 288.0,
        width: 960.0,
        height: 528.0,
    }
}

#[test]
fn next_and_previous_display_scale_onto_neighbors() {
    let primary = primary();
    let right = right_screen();
    let left = left_screen();
    let current = centered();
    assert_rect(
        compute_preset_rect(
            WindowPreset::NextDisplay,
            current,
            primary,
            &[primary, right],
        ),
        AxRect {
            x: 2280.0,
            y: 405.0,
            width: 720.0,
            height: 450.0,
        },
    );
    assert_rect(
        compute_preset_rect(
            WindowPreset::NextDisplay,
            current,
            primary,
            &[primary, left],
        ),
        AxRect {
            x: -1080.0,
            y: 405.0,
            width: 720.0,
            height: 450.0,
        },
    );
    let screens = [left, primary, right];
    assert_rect(
        compute_preset_rect(WindowPreset::NextDisplay, current, primary, &screens),
        AxRect {
            x: 2280.0,
            y: 405.0,
            width: 720.0,
            height: 450.0,
        },
    );
    assert_rect(
        compute_preset_rect(WindowPreset::PrevDisplay, current, primary, &screens),
        AxRect {
            x: -1080.0,
            y: 405.0,
            width: 720.0,
            height: 450.0,
        },
    );
    let on_right = AxRect {
        x: 2280.0,
        y: 405.0,
        width: 720.0,
        height: 450.0,
    };
    assert_rect(
        compute_preset_rect(
            WindowPreset::NextDisplay,
            on_right,
            right,
            &[primary, right],
        ),
        current,
    );
    let overflow = AxRect {
        x: -50.0,
        y: 24.0,
        width: 3000.0,
        height: 500.0,
    };
    let clamped = compute_preset_rect(
        WindowPreset::NextDisplay,
        overflow,
        primary,
        &[primary, right],
    );
    assert!(clamped.x >= right.x - 1e-6);
    assert!(clamped.y >= right.y - 1e-6);
    assert!(clamped.x + clamped.width <= right.x + right.width + 1e-6);
    assert!(clamped.y + clamped.height <= right.y + right.height + 1e-6);
    assert!((clamped.width - right.width).abs() < 1e-6);
    let half = compute_preset_rect(WindowPreset::LeftHalf, overflow, primary, &[primary]);
    assert_rect(
        compute_preset_rect(WindowPreset::NextDisplay, half, primary, &[primary]),
        half,
    );
    assert_rect(
        compute_preset_rect(WindowPreset::Restore, current, primary, &[primary, right]),
        current,
    );
    assert_eq!(
        geom::screen_containing(
            AxRect {
                x: -1440.0,
                y: 180.0,
                width: 720.0,
                height: 900.0,
            },
            &screens,
        ),
        Some(left)
    );
}

#[test]
fn snap_rounds_tiles_but_preserves_centered_size() {
    let bounds = primary();
    let fractional = AxRect {
        x: 10.4,
        y: 24.6,
        width: 100.2,
        height: 80.8,
    };
    let snapped = geom::snap_for_apply(false, false, fractional, bounds);
    assert_rect(
        snapped,
        AxRect {
            x: 10.0,
            y: 25.0,
            width: 100.0,
            height: 81.0,
        },
    );
    let centered = geom::snap_for_apply(true, false, fractional, bounds);
    assert!((centered.width - fractional.width).abs() < 1e-9);
    assert!((centered.height - fractional.height).abs() < 1e-9);
    assert_rect(
        geom::snap_for_apply(false, true, fractional, bounds),
        fractional,
    );
    let outside = AxRect {
        x: -40.0,
        y: -10.0,
        width: 4000.0,
        height: 80.2,
    };
    let contained = geom::snap_for_apply(false, false, outside, bounds);
    assert!(contained.x >= bounds.x - 1e-6);
    assert!(contained.width <= bounds.width + 1e-6);
    assert!((contained.width - bounds.width).abs() < 1e-6);
}

#[test]
fn rejects_bad_frames_without_touching_ax() {
    let bad = set_window_frame(
        0,
        AxRect {
            x: 0.0,
            y: 0.0,
            width: 10.0,
            height: 10.0,
        },
    )
    .unwrap_err();
    match window_platform_access() {
        PlatformAccess::Unsupported => assert!(matches!(bad, AxCallError::Unsupported)),
        _ => assert!(matches!(bad, AxCallError::Failed(message) if message.contains("invalid"))),
    }
    let nan = set_window_frame(
        12,
        AxRect {
            x: f64::NAN,
            y: 0.0,
            width: 10.0,
            height: 10.0,
        },
    )
    .unwrap_err();
    assert!(matches!(
        nan,
        AxCallError::Failed(_) | AxCallError::Unsupported
    ));
    let preset = apply_window_preset(-1, WindowPreset::Maximize).unwrap_err();
    match window_platform_access() {
        PlatformAccess::Unsupported => assert!(matches!(preset, AxCallError::Unsupported)),
        _ => assert!(matches!(preset, AxCallError::Failed(_))),
    }
}
