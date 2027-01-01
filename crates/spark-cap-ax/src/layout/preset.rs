use serde::{Deserialize, Serialize};

use super::geom;
use crate::types::AxRect;

/// Window layout presets. Names match the built-in window manager, plus thirds and previous display.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum WindowPreset {
    LeftHalf,
    RightHalf,
    TopHalf,
    BottomHalf,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
    Maximize,
    AlmostMaximize,
    Center,
    LeftThird,
    CenterThird,
    RightThird,
    LeftTwoThirds,
    RightTwoThirds,
    NextDisplay,
    PrevDisplay,
    Restore,
}

impl WindowPreset {
    pub const ALL: [Self; 19] = [
        Self::LeftHalf,
        Self::RightHalf,
        Self::TopHalf,
        Self::BottomHalf,
        Self::TopLeft,
        Self::TopRight,
        Self::BottomLeft,
        Self::BottomRight,
        Self::Maximize,
        Self::AlmostMaximize,
        Self::Center,
        Self::LeftThird,
        Self::CenterThird,
        Self::RightThird,
        Self::LeftTwoThirds,
        Self::RightTwoThirds,
        Self::NextDisplay,
        Self::PrevDisplay,
        Self::Restore,
    ];

    pub const fn id(self) -> &'static str {
        match self {
            Self::LeftHalf => "left-half",
            Self::RightHalf => "right-half",
            Self::TopHalf => "top-half",
            Self::BottomHalf => "bottom-half",
            Self::TopLeft => "top-left",
            Self::TopRight => "top-right",
            Self::BottomLeft => "bottom-left",
            Self::BottomRight => "bottom-right",
            Self::Maximize => "maximize",
            Self::AlmostMaximize => "almost-maximize",
            Self::Center => "center",
            Self::LeftThird => "left-third",
            Self::CenterThird => "center-third",
            Self::RightThird => "right-third",
            Self::LeftTwoThirds => "left-two-thirds",
            Self::RightTwoThirds => "right-two-thirds",
            Self::NextDisplay => "next-display",
            Self::PrevDisplay => "prev-display",
            Self::Restore => "restore",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::LeftHalf => "Left Half",
            Self::RightHalf => "Right Half",
            Self::TopHalf => "Top Half",
            Self::BottomHalf => "Bottom Half",
            Self::TopLeft => "Top Left",
            Self::TopRight => "Top Right",
            Self::BottomLeft => "Bottom Left",
            Self::BottomRight => "Bottom Right",
            Self::Maximize => "Maximize",
            Self::AlmostMaximize => "Almost Maximize",
            Self::Center => "Center",
            Self::LeftThird => "Left Third",
            Self::CenterThird => "Center Third",
            Self::RightThird => "Right Third",
            Self::LeftTwoThirds => "Left Two Thirds",
            Self::RightTwoThirds => "Right Two Thirds",
            Self::NextDisplay => "Next Display",
            Self::PrevDisplay => "Previous Display",
            Self::Restore => "Restore Window",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        let key = id.trim();
        if key.is_empty() {
            return None;
        }
        Self::ALL
            .into_iter()
            .find(|preset| {
                preset.id().eq_ignore_ascii_case(key) || preset.label().eq_ignore_ascii_case(key)
            })
            .or_else(|| {
                ALIASES
                    .iter()
                    .find(|(alias, _)| alias.eq_ignore_ascii_case(key))
                    .map(|(_, preset)| *preset)
            })
    }
}

const ALIASES: &[(&str, WindowPreset)] = &[
    ("left", WindowPreset::LeftHalf),
    ("left half", WindowPreset::LeftHalf),
    ("左半屏", WindowPreset::LeftHalf),
    ("right", WindowPreset::RightHalf),
    ("right half", WindowPreset::RightHalf),
    ("右半屏", WindowPreset::RightHalf),
    ("top", WindowPreset::TopHalf),
    ("top half", WindowPreset::TopHalf),
    ("上半屏", WindowPreset::TopHalf),
    ("bottom", WindowPreset::BottomHalf),
    ("bottom half", WindowPreset::BottomHalf),
    ("下半屏", WindowPreset::BottomHalf),
    ("upper left", WindowPreset::TopLeft),
    ("左上", WindowPreset::TopLeft),
    ("左上角", WindowPreset::TopLeft),
    ("upper right", WindowPreset::TopRight),
    ("右上", WindowPreset::TopRight),
    ("右上角", WindowPreset::TopRight),
    ("lower left", WindowPreset::BottomLeft),
    ("左下", WindowPreset::BottomLeft),
    ("左下角", WindowPreset::BottomLeft),
    ("lower right", WindowPreset::BottomRight),
    ("右下", WindowPreset::BottomRight),
    ("右下角", WindowPreset::BottomRight),
    ("max", WindowPreset::Maximize),
    ("fullscreen", WindowPreset::Maximize),
    ("full screen", WindowPreset::Maximize),
    ("最大化", WindowPreset::Maximize),
    ("全屏", WindowPreset::Maximize),
    ("almost", WindowPreset::AlmostMaximize),
    ("almost maximize", WindowPreset::AlmostMaximize),
    ("85%", WindowPreset::AlmostMaximize),
    ("居中放大", WindowPreset::AlmostMaximize),
    ("centre", WindowPreset::Center),
    ("middle", WindowPreset::Center),
    ("居中", WindowPreset::Center),
    ("left third", WindowPreset::LeftThird),
    ("左三分之一", WindowPreset::LeftThird),
    ("center third", WindowPreset::CenterThird),
    ("中三分之一", WindowPreset::CenterThird),
    ("right third", WindowPreset::RightThird),
    ("右三分之一", WindowPreset::RightThird),
    ("left two thirds", WindowPreset::LeftTwoThirds),
    ("左三分之二", WindowPreset::LeftTwoThirds),
    ("right two thirds", WindowPreset::RightTwoThirds),
    ("右三分之二", WindowPreset::RightTwoThirds),
    ("next screen", WindowPreset::NextDisplay),
    ("next monitor", WindowPreset::NextDisplay),
    ("下一块屏幕", WindowPreset::NextDisplay),
    ("下一屏幕", WindowPreset::NextDisplay),
    ("prev", WindowPreset::PrevDisplay),
    ("prev display", WindowPreset::PrevDisplay),
    ("previous display", WindowPreset::PrevDisplay),
    ("previous screen", WindowPreset::PrevDisplay),
    ("上一屏幕", WindowPreset::PrevDisplay),
    ("上一块屏幕", WindowPreset::PrevDisplay),
    ("undo", WindowPreset::Restore),
    ("restore window", WindowPreset::Restore),
    ("恢复", WindowPreset::Restore),
    ("恢复原大小", WindowPreset::Restore),
    ("还原", WindowPreset::Restore),
];

pub(crate) fn compute_preset_rect(
    preset: WindowPreset,
    current: AxRect,
    active: AxRect,
    screens: &[AxRect],
) -> AxRect {
    if preset == WindowPreset::Restore || !geom::usable_screen(active) {
        return current;
    }
    match preset {
        WindowPreset::LeftHalf => geom::vertical_half(active, false),
        WindowPreset::RightHalf => geom::vertical_half(active, true),
        WindowPreset::TopHalf => geom::horizontal_half(active, false),
        WindowPreset::BottomHalf => geom::horizontal_half(active, true),
        WindowPreset::TopLeft => geom::quarter(active, false, false),
        WindowPreset::TopRight => geom::quarter(active, true, false),
        WindowPreset::BottomLeft => geom::quarter(active, false, true),
        WindowPreset::BottomRight => geom::quarter(active, true, true),
        WindowPreset::Maximize => active,
        WindowPreset::AlmostMaximize => geom::almost_maximize(active),
        WindowPreset::Center => geom::center_window(current, active),
        WindowPreset::LeftThird => geom::vertical_third(active, 0),
        WindowPreset::CenterThird => geom::vertical_third(active, 1),
        WindowPreset::RightThird => geom::vertical_third(active, 2),
        WindowPreset::LeftTwoThirds => geom::vertical_two_thirds(active, false),
        WindowPreset::RightTwoThirds => geom::vertical_two_thirds(active, true),
        WindowPreset::NextDisplay => geom::move_display(current, active, screens, true),
        WindowPreset::PrevDisplay => geom::move_display(current, active, screens, false),
        WindowPreset::Restore => current,
    }
}
