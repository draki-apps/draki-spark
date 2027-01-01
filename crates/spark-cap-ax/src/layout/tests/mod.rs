use super::{
    WindowPreset, commit_layout_memory, compute_preset_rect, saved_frame, visible_frame_to_ax_rect,
};
use crate::types::{AxRect, ScreenRect};

mod displays;

fn assert_rect(actual: AxRect, expected: AxRect) {
    let epsilon = 1e-6;
    assert!(
        (actual.x - expected.x).abs() < epsilon
            && (actual.y - expected.y).abs() < epsilon
            && (actual.width - expected.width).abs() < epsilon
            && (actual.height - expected.height).abs() < epsilon,
        "rect {actual:?} != {expected:?}"
    );
}

fn primary() -> AxRect {
    AxRect {
        x: 0.0,
        y: 24.0,
        width: 1920.0,
        height: 1056.0,
    }
}

fn right_screen() -> AxRect {
    AxRect {
        x: 1920.0,
        y: 180.0,
        width: 1440.0,
        height: 900.0,
    }
}

fn left_screen() -> AxRect {
    AxRect {
        x: -1440.0,
        y: 180.0,
        width: 1440.0,
        height: 900.0,
    }
}

fn dummy() -> AxRect {
    AxRect {
        x: 1.0,
        y: 2.0,
        width: 3.0,
        height: 4.0,
    }
}

#[test]
fn converts_appkit_visible_frames_to_accessibility_space() {
    let height = 1080.0;
    let bottom_dock = visible_frame_to_ax_rect(
        height,
        ScreenRect {
            x: 0.0,
            y: 70.0,
            width: 1920.0,
            height: 986.0,
        },
    );
    assert_rect(
        bottom_dock,
        AxRect {
            x: 0.0,
            y: 24.0,
            width: 1920.0,
            height: 986.0,
        },
    );
    assert_rect(
        compute_preset_rect(WindowPreset::Maximize, dummy(), bottom_dock, &[bottom_dock]),
        bottom_dock,
    );
    let left_dock = visible_frame_to_ax_rect(
        height,
        ScreenRect {
            x: 80.0,
            y: 0.0,
            width: 1840.0,
            height: 1056.0,
        },
    );
    assert_rect(
        left_dock,
        AxRect {
            x: 80.0,
            y: 24.0,
            width: 1840.0,
            height: 1056.0,
        },
    );
    assert_rect(
        visible_frame_to_ax_rect(
            height,
            ScreenRect {
                x: 1920.0,
                y: 0.0,
                width: 1440.0,
                height: 900.0,
            },
        ),
        right_screen(),
    );
    assert_rect(
        visible_frame_to_ax_rect(
            height,
            ScreenRect {
                x: -1440.0,
                y: 0.0,
                width: 1440.0,
                height: 900.0,
            },
        ),
        left_screen(),
    );
    assert_rect(
        visible_frame_to_ax_rect(
            height,
            ScreenRect {
                x: 0.0,
                y: 1080.0,
                width: 1440.0,
                height: 900.0,
            },
        ),
        AxRect {
            x: 0.0,
            y: -900.0,
            width: 1440.0,
            height: 900.0,
        },
    );
    assert_rect(
        visible_frame_to_ax_rect(
            height,
            ScreenRect {
                x: 0.0,
                y: -900.0,
                width: 1440.0,
                height: 900.0,
            },
        ),
        AxRect {
            x: 0.0,
            y: 1080.0,
            width: 1440.0,
            height: 900.0,
        },
    );
}

#[test]
fn halves_quarters_and_thirds_tile_the_visible_frame() {
    let screen = primary();
    let left = compute_preset_rect(WindowPreset::LeftHalf, dummy(), screen, &[screen]);
    let right = compute_preset_rect(WindowPreset::RightHalf, dummy(), screen, &[screen]);
    let top = compute_preset_rect(WindowPreset::TopHalf, dummy(), screen, &[screen]);
    let bottom = compute_preset_rect(WindowPreset::BottomHalf, dummy(), screen, &[screen]);
    assert_rect(
        left,
        AxRect {
            x: 0.0,
            y: 24.0,
            width: 960.0,
            height: 1056.0,
        },
    );
    assert_rect(
        right,
        AxRect {
            x: 960.0,
            y: 24.0,
            width: 960.0,
            height: 1056.0,
        },
    );
    assert!((left.width + right.width - screen.width).abs() < 1e-6);
    assert!((top.height + bottom.height - screen.height).abs() < 1e-6);
    let top_left = compute_preset_rect(WindowPreset::TopLeft, dummy(), screen, &[screen]);
    assert!((top_left.x - left.x).abs() < 1e-6 && (top_left.width - left.width).abs() < 1e-6);
    assert!((top_left.height - top.height).abs() < 1e-6);
    let odd = AxRect {
        x: 10.0,
        y: -20.0,
        width: 1001.0,
        height: 501.0,
    };
    let left_third = compute_preset_rect(WindowPreset::LeftThird, dummy(), odd, &[odd]);
    let center_third = compute_preset_rect(WindowPreset::CenterThird, dummy(), odd, &[odd]);
    let right_third = compute_preset_rect(WindowPreset::RightThird, dummy(), odd, &[odd]);
    assert_rect(
        left_third,
        AxRect {
            x: 10.0,
            y: -20.0,
            width: 333.0,
            height: 501.0,
        },
    );
    assert_rect(
        center_third,
        AxRect {
            x: 343.0,
            y: -20.0,
            width: 333.0,
            height: 501.0,
        },
    );
    assert_rect(
        right_third,
        AxRect {
            x: 676.0,
            y: -20.0,
            width: 335.0,
            height: 501.0,
        },
    );
    assert!((left_third.width + center_third.width + right_third.width - odd.width).abs() < 1e-6);
    let left_two = compute_preset_rect(WindowPreset::LeftTwoThirds, dummy(), odd, &[odd]);
    let right_two = compute_preset_rect(WindowPreset::RightTwoThirds, dummy(), odd, &[odd]);
    assert!((left_two.width - (333.0 + 333.0)).abs() < 1e-6);
    assert!((right_two.x - center_third.x).abs() < 1e-6);
    assert!((right_two.width - (333.0 + 335.0)).abs() < 1e-6);
    assert_rect(
        compute_preset_rect(WindowPreset::Maximize, dummy(), odd, &[odd]),
        odd,
    );
}

#[test]
fn center_preserves_size_and_almost_maximize_is_eighty_five_percent() {
    let screen = AxRect {
        x: 80.0,
        y: 24.0,
        width: 1840.0,
        height: 1056.0,
    };
    let current = AxRect {
        x: 10.0,
        y: 40.0,
        width: 400.0,
        height: 300.0,
    };
    assert_rect(
        compute_preset_rect(WindowPreset::Center, current, screen, &[screen]),
        AxRect {
            x: 800.0,
            y: 402.0,
            width: 400.0,
            height: 300.0,
        },
    );
    let almost = compute_preset_rect(WindowPreset::AlmostMaximize, dummy(), screen, &[screen]);
    assert!((almost.width / screen.width - 0.85).abs() < 1e-12);
    assert!((almost.height / screen.height - 0.85).abs() < 1e-12);
    assert!((almost.x - (screen.x + (screen.width - almost.width) * 0.5)).abs() < 1e-9);
    let unusable = AxRect {
        x: 0.0,
        y: 0.0,
        width: 0.0,
        height: 10.0,
    };
    assert_rect(
        compute_preset_rect(WindowPreset::LeftHalf, current, unusable, &[unusable]),
        current,
    );
}

#[test]
fn preset_ids_round_trip_including_aliases() {
    for preset in WindowPreset::ALL {
        assert_eq!(WindowPreset::from_id(preset.id()), Some(preset));
        assert_eq!(WindowPreset::from_id(preset.label()), Some(preset));
        let json = serde_json::to_string(&preset).unwrap();
        assert_eq!(json, format!("\"{}\"", preset.id()));
        assert_eq!(serde_json::from_str::<WindowPreset>(&json).unwrap(), preset);
    }
    assert_eq!(
        WindowPreset::from_id("左半屏"),
        Some(WindowPreset::LeftHalf)
    );
    assert_eq!(WindowPreset::from_id("centre"), Some(WindowPreset::Center));
    assert_eq!(
        WindowPreset::from_id("previous display"),
        Some(WindowPreset::PrevDisplay)
    );
    assert_eq!(
        WindowPreset::from_id("85%"),
        Some(WindowPreset::AlmostMaximize)
    );
    assert!(WindowPreset::from_id("bluetooth").is_none());
    assert!(WindowPreset::from_id("   ").is_none());
}

#[test]
fn memory_keeps_the_frame_from_before_the_first_snap() {
    let pid = 910_001;
    let original = AxRect {
        x: 120.0,
        y: 80.0,
        width: 640.0,
        height: 400.0,
    };
    commit_layout_memory(pid, WindowPreset::Restore, original);
    commit_layout_memory(pid, WindowPreset::LeftHalf, original);
    commit_layout_memory(
        pid,
        WindowPreset::RightHalf,
        AxRect {
            x: 1.0,
            y: 1.0,
            width: 2.0,
            height: 2.0,
        },
    );
    assert_rect(saved_frame(pid).unwrap(), original);
    commit_layout_memory(pid, WindowPreset::Restore, original);
    assert!(saved_frame(pid).is_none());
}
