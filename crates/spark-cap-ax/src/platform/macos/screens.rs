use std::ffi::c_void;

use spark_plugin_sdk::macos_ax::AxCallError;

use super::cf::{self, AutoreleasePool};
use super::link::{self, CgRect};
use super::try_on_main;
use crate::sanitize::MAX_DISPLAYS;
use crate::types::{AxRect, DisplayInfo, ScreenRect};

struct RawScreen {
    frame: ScreenRect,
    visible: ScreenRect,
    scale: f64,
}

pub(crate) fn list_display_infos() -> Result<Vec<DisplayInfo>, AxCallError> {
    if let Some(Ok(infos)) = try_on_main(read_displays)
        && !infos.is_empty()
    {
        return Ok(infos);
    }
    Ok(read_cg_fallback_displays())
}

fn read_displays() -> Result<Vec<DisplayInfo>, AxCallError> {
    let _pool = AutoreleasePool::new();
    let screens = appkit_screens();
    let Some(height) = primary_screen_height(&screens) else {
        return Ok(Vec::new());
    };
    let ids = active_display_ids();
    let cg_frames: Vec<(u32, ScreenRect)> = ids
        .iter()
        .copied()
        .map(|id| {
            let bounds = unsafe { link::CGDisplayBounds(id) };
            (id, cg_bounds_to_appkit(height, bounds))
        })
        .collect();
    let main = unsafe { link::CGMainDisplayID() };
    let mut infos = Vec::new();
    for screen in screens.into_iter().take(MAX_DISPLAYS) {
        if screen.visible.width <= 1.0 || screen.visible.height <= 1.0 {
            continue;
        }
        let visible_ax = AxRect {
            x: screen.visible.x,
            y: height - (screen.visible.y + screen.visible.height),
            width: screen.visible.width,
            height: screen.visible.height,
        };
        if !visible_ax.width.is_finite() || visible_ax.width <= 0.0 || visible_ax.height <= 0.0 {
            continue;
        }
        let id = match_display_id(&screen.frame, &cg_frames).unwrap_or(0);
        infos.push(DisplayInfo {
            id,
            primary: id == main || is_primary_frame(screen.frame),
            scale: if screen.scale.is_finite() && screen.scale > 0.0 {
                screen.scale
            } else {
                1.0
            },
            frame: screen.frame,
            visible_frame: screen.visible,
            visible_ax,
        });
    }
    Ok(infos)
}

/// Thread-safe CoreGraphics fallback used when headless or when the main AppKit queue is busy.
fn read_cg_fallback_displays() -> Vec<DisplayInfo> {
    let ids = active_display_ids();
    if ids.is_empty() {
        return Vec::new();
    }
    let Some(primary_h) = cg_primary_height() else {
        return Vec::new();
    };
    let main = unsafe { link::CGMainDisplayID() };
    let mut infos = Vec::new();
    for id in ids.into_iter().take(MAX_DISPLAYS) {
        let b = unsafe { link::CGDisplayBounds(id) };
        if !b.origin.x.is_finite()
            || !b.origin.y.is_finite()
            || !b.size.width.is_finite()
            || !b.size.height.is_finite()
            || b.size.width <= 1.0
            || b.size.height <= 1.0
        {
            continue;
        }
        let frame = cg_bounds_to_appkit(primary_h, b);
        infos.push(DisplayInfo {
            id,
            primary: id == main || is_primary_frame(frame),
            scale: 1.0,
            frame,
            visible_frame: frame,
            visible_ax: AxRect {
                x: b.origin.x,
                y: b.origin.y,
                width: b.size.width,
                height: b.size.height,
            },
        });
    }
    infos
}

fn appkit_screens() -> Vec<RawScreen> {
    unsafe {
        let _version = link::NSAppKitVersionNumber;
        let class = link::objc_getClass(c"NSScreen".as_ptr());
        if class.is_null() {
            return Vec::new();
        }
        let screens = cf::msg0(class, cf::selector(c"screens"));
        if screens.is_null() {
            return Vec::new();
        }
        let count = cf::msg_usize(screens, cf::selector(c"count")).min(MAX_DISPLAYS);
        let mut out = Vec::with_capacity(count);
        for index in 0..count {
            let screen = cf::msg_index(screens, cf::selector(c"objectAtIndex:"), index);
            let Some(frame) = read_ns_rect(screen, cf::selector(c"frame")) else {
                continue;
            };
            let Some(visible) = read_ns_rect(screen, cf::selector(c"visibleFrame")) else {
                continue;
            };
            let scale = cf::msg_f64(screen, cf::selector(c"backingScaleFactor"));
            out.push(RawScreen {
                frame,
                visible,
                scale,
            });
        }
        out
    }
}

fn read_ns_rect(screen: *mut c_void, sel: *const c_void) -> Option<ScreenRect> {
    if screen.is_null() {
        return None;
    }
    let rect = unsafe { cf::msg_rect(screen, sel) };
    let parsed = ScreenRect {
        x: rect.origin.x,
        y: rect.origin.y,
        width: rect.size.width,
        height: rect.size.height,
    };
    if parsed.x.is_finite()
        && parsed.y.is_finite()
        && parsed.width.is_finite()
        && parsed.height.is_finite()
        && parsed.width >= 0.0
        && parsed.height >= 0.0
    {
        Some(parsed)
    } else {
        None
    }
}

fn primary_screen_height(screens: &[RawScreen]) -> Option<f64> {
    if let Some(screen) = screens.iter().find(|screen| is_primary_frame(screen.frame)) {
        return Some(screen.frame.height);
    }
    cg_primary_height().or_else(|| {
        screens
            .first()
            .filter(|screen| screen.frame.height > 1.0)
            .map(|screen| screen.frame.height)
    })
}

fn cg_primary_height() -> Option<f64> {
    let bounds = unsafe { link::CGDisplayBounds(link::CGMainDisplayID()) };
    if bounds.size.height.is_finite() && bounds.size.height > 1.0 {
        Some(bounds.size.height)
    } else {
        None
    }
}

fn is_primary_frame(frame: ScreenRect) -> bool {
    frame.x.abs() <= 0.5 && frame.y.abs() <= 0.5 && frame.height > 1.0
}

fn active_display_ids() -> Vec<u32> {
    let mut ids = [0u32; MAX_DISPLAYS];
    let mut count = 0u32;
    let err = unsafe {
        link::CGGetActiveDisplayList(MAX_DISPLAYS as u32, ids.as_mut_ptr(), &raw mut count)
    };
    if err != 0 {
        return Vec::new();
    }
    let count = usize::try_from(count).unwrap_or(0).min(ids.len());
    ids[..count].to_vec()
}

fn cg_bounds_to_appkit(primary_height: f64, bounds: CgRect) -> ScreenRect {
    ScreenRect {
        x: bounds.origin.x,
        y: primary_height - (bounds.origin.y + bounds.size.height),
        width: bounds.size.width,
        height: bounds.size.height,
    }
}

fn match_display_id(frame: &ScreenRect, cg_frames: &[(u32, ScreenRect)]) -> Option<u32> {
    cg_frames
        .iter()
        .find(|(_, candidate)| rects_near(*frame, *candidate))
        .map(|(id, _)| *id)
}

fn rects_near(left: ScreenRect, right: ScreenRect) -> bool {
    (left.x - right.x).abs() <= 1.0
        && (left.y - right.y).abs() <= 1.0
        && (left.width - right.width).abs() <= 1.0
        && (left.height - right.height).abs() <= 1.0
}
