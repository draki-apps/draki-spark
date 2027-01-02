use crate::types::{AxRect, DisplayInfo, ScreenRect};

pub(crate) const WS_CHILD: u32 = 0x4000_0000;
pub(crate) const WS_EX_TOOLWINDOW: u32 = 0x0000_0080;
pub(crate) const WS_EX_APPWINDOW: u32 = 0x0004_0000;
pub(crate) const WS_EX_NOACTIVATE: u32 = 0x0800_0000;

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct WinRect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl WinRect {
    pub(crate) const fn width(self) -> i32 {
        self.right.saturating_sub(self.left)
    }

    pub(crate) const fn height(self) -> i32 {
        self.bottom.saturating_sub(self.top)
    }

    pub(crate) const fn is_non_empty(self) -> bool {
        self.right > self.left && self.bottom > self.top
    }
}

#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub(crate) fn exe_stem(path: &str) -> Option<String> {
    let base = path.rsplit(['\\', '/']).find(|s| !s.is_empty())?;
    let stem = match base.len().checked_sub(4).filter(|&idx| idx > 0) {
        Some(idx)
            if base
                .get(idx..)
                .is_some_and(|ext| ext.eq_ignore_ascii_case(".exe")) =>
        {
            &base[..idx]
        }
        _ => base,
    };
    let trimmed = stem.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

fn clamp_win_i32(value: f64) -> i32 {
    if value.is_finite() {
        value.round().clamp(-1_000_000.0, 1_000_000.0) as i32
    } else {
        0
    }
}

pub(crate) fn should_list_win32_window(
    visible: bool,
    cloaked: u32,
    style: u32,
    ex_style: u32,
    has_owner: bool,
) -> bool {
    if !visible || cloaked != 0 || (style & WS_CHILD) != 0 {
        return false;
    }
    if (ex_style & WS_EX_APPWINDOW) != 0 {
        return true;
    }
    (ex_style & (WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE)) == 0 && !has_owner
}

pub(crate) fn is_win32_shell_class(class_name: &str) -> bool {
    matches!(
        class_name.trim(),
        "Progman"
            | "WorkerW"
            | "Shell_TrayWnd"
            | "Shell_SecondaryTrayWnd"
            | "MultitaskingViewFrame"
            | "ForegroundStaging"
    )
}

/// Compensates `target` (visible screen frame) for Windows 10/11 DWM invisible resize borders
/// (`DWMWA_EXTENDED_FRAME_BOUNDS` vs `GetWindowRect`) so tiled windows sit flush without gaps.
pub(crate) fn compensate_dwm_frame(
    target: AxRect,
    outer: WinRect,
    extended: Option<WinRect>,
) -> WinRect {
    let tx = clamp_win_i32(target.x);
    let ty = clamp_win_i32(target.y);
    let tw = clamp_win_i32(target.width).max(1);
    let th = clamp_win_i32(target.height).max(1);
    let Some(ext) = extended.filter(|r| r.is_non_empty() && outer.is_non_empty()) else {
        return WinRect {
            left: tx,
            top: ty,
            right: tx.saturating_add(tw),
            bottom: ty.saturating_add(th),
        };
    };
    let pad_left = ext.left.saturating_sub(outer.left).clamp(-64, 64);
    let pad_top = ext.top.saturating_sub(outer.top).clamp(-64, 64);
    let pad_right = outer.right.saturating_sub(ext.right).clamp(-64, 64);
    let pad_bottom = outer.bottom.saturating_sub(ext.bottom).clamp(-64, 64);
    let out_w = tw.saturating_add(pad_left).saturating_add(pad_right).max(1);
    let out_h = th.saturating_add(pad_top).saturating_add(pad_bottom).max(1);
    let left = tx.saturating_sub(pad_left);
    let top = ty.saturating_sub(pad_top);
    WinRect {
        left,
        top,
        right: left.saturating_add(out_w),
        bottom: top.saturating_add(out_h),
    }
}

pub(crate) fn visible_ax_from_win_rects(
    outer: WinRect,
    extended: Option<WinRect>,
) -> Option<AxRect> {
    let chosen = extended
        .filter(|r| r.is_non_empty())
        .or_else(|| outer.is_non_empty().then_some(outer))?;
    Some(AxRect {
        x: f64::from(chosen.left),
        y: f64::from(chosen.top),
        width: f64::from(chosen.width()),
        height: f64::from(chosen.height()),
    })
}

pub(crate) fn display_info_from_monitor(
    id: u32,
    monitor: WinRect,
    work: WinRect,
    primary: bool,
    primary_height: f64,
) -> Option<DisplayInfo> {
    if !monitor.is_non_empty() || !work.is_non_empty() || primary_height <= 0.0 {
        return None;
    }
    let to_screen = |r: WinRect| ScreenRect {
        x: f64::from(r.left),
        y: primary_height - f64::from(r.bottom),
        width: f64::from(r.width()),
        height: f64::from(r.height()),
    };
    Some(DisplayInfo {
        id,
        primary,
        scale: 1.0,
        frame: to_screen(monitor),
        visible_frame: to_screen(work),
        visible_ax: AxRect {
            x: f64::from(work.left),
            y: f64::from(work.top),
            width: f64::from(work.width()),
            height: f64::from(work.height()),
        },
    })
}
