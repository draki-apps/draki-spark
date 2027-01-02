//! Pure window geometry plus platform calls that read screens and write frames.
//!
//! Layout math uses Accessibility/Desktop coordinates: top-left origin on the primary
//! display, Y growing downward. [`visible_frame_to_ax_rect`] converts an AppKit
//! visible frame (bottom-left origin, Y upward) into that space.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::Duration;

use spark_plugin_sdk::macos_ax::{AxCallError, PlatformAccess, ax_error_message};

use crate::platform::window_platform_access;
use crate::task::{blocking_within, clarify};
mod geom;
mod preset;

#[cfg(test)]
mod tests;

pub use crate::types::{AxRect, DisplayInfo, ScreenRect};
pub use preset::WindowPreset;

const PLACE_CAP: Duration = Duration::from_secs(2);
pub(crate) const MAX_SAVED_LAYOUT_FRAMES: usize = 256;

pub fn visible_frame_to_ax_rect(primary_screen_height: f64, visible: ScreenRect) -> AxRect {
    geom::visible_frame_to_ax_rect(primary_screen_height, visible)
}

pub fn compute_preset_rect(
    preset: WindowPreset,
    current: AxRect,
    active_screen: AxRect,
    all_screens: &[AxRect],
) -> AxRect {
    preset::compute_preset_rect(preset, current, active_screen, all_screens)
}

pub fn list_displays() -> Result<Vec<DisplayInfo>, AxCallError> {
    if let Some(fixture) = spark_core::bdd_fixture::active()
        && fixture.has_ax_windows()
    {
        return Ok(crate::fixture::default_displays());
    }
    if window_platform_access() == PlatformAccess::Unsupported {
        return Err(AxCallError::Unsupported);
    }
    crate::platform::list_display_infos().map_err(|err| clarify(err, "Display listing"))
}

pub async fn list_displays_async() -> Result<Vec<DisplayInfo>, AxCallError> {
    blocking_within(PLACE_CAP, list_displays).await
}

/// Move the frontmost window of `pid` to `preset`. The returned frame is the one written.
pub fn apply_window_preset(pid: i32, preset: WindowPreset) -> Result<AxRect, AxCallError> {
    if let Some(fixture) = spark_core::bdd_fixture::active() {
        if fixture.is_accessibility_denied() {
            return Err(AxCallError::Untrusted);
        }
        if fixture.has_ax_windows() {
            if pid <= 0 {
                return Err(failed("invalid application"));
            }
            let displays = crate::fixture::default_displays();
            let screens: Vec<AxRect> = displays.into_iter().map(|d| d.visible_ax).collect();
            let current = fixture
                .ax_window_frame(pid)
                .map(crate::fixture::rect_from_array)
                .ok_or_else(|| failed("couldn't reach that application"))?;
            let active = geom::screen_containing(current, &screens).unwrap_or(current);
            let saved = fixture
                .saved_window_frame(pid)
                .map(crate::fixture::rect_from_array);
            let (target, bounds) = planned_frame(preset, current, active, &screens, saved)?;
            let applied = geom::snap_for_apply(
                preset == WindowPreset::Center,
                preset == WindowPreset::Restore,
                target,
                bounds,
            );
            fixture.commit_window_preset(
                pid,
                preset.id(),
                preset == WindowPreset::Restore,
                crate::fixture::rect_to_array(current),
                crate::fixture::rect_to_array(applied),
            );
            return Ok(applied);
        }
    }
    let access = window_platform_access();
    if access == PlatformAccess::Unsupported {
        return Err(AxCallError::Unsupported);
    }
    if pid <= 0 {
        return Err(failed("invalid application"));
    }
    if access == PlatformAccess::Untrusted {
        return Err(AxCallError::Untrusted);
    }
    let displays = list_displays()?;
    let screens: Vec<AxRect> = displays
        .into_iter()
        .map(|display| display.visible_ax)
        .collect();
    if screens.is_empty() && preset != WindowPreset::Restore {
        return Err(failed("Couldn't read the screen layout"));
    }
    let current =
        crate::platform::front_window_frame(pid).map_err(|err| clarify(err, "Window move"))?;
    let active = geom::screen_containing(current, &screens).unwrap_or(current);
    let saved = lock_memory().get(&pid).copied();
    let (target, bounds) = planned_frame(preset, current, active, &screens, saved)?;
    let applied = geom::snap_for_apply(
        preset == WindowPreset::Center,
        preset == WindowPreset::Restore,
        target,
        bounds,
    );
    crate::platform::assign_window_frame(pid, applied)
        .map_err(|err| clarify(err, "Window move"))?;
    commit_layout_memory(pid, preset, current);
    Ok(applied)
}

pub async fn apply_window_preset_async(
    pid: i32,
    preset: WindowPreset,
) -> Result<AxRect, AxCallError> {
    blocking_within(PLACE_CAP, move || apply_window_preset(pid, preset)).await
}

/// Write an Accessibility-space frame. Width and height must be finite and positive.
pub fn set_window_frame(pid: i32, rect: AxRect) -> Result<(), AxCallError> {
    if let Some(fixture) = spark_core::bdd_fixture::active() {
        if fixture.is_accessibility_denied() {
            return Err(AxCallError::Untrusted);
        }
        if fixture.has_ax_windows() {
            if pid <= 0 || !geom::finite_rect(rect) || rect.width <= 0.0 || rect.height <= 0.0 {
                return Err(failed("invalid window frame"));
            }
            return fixture
                .commit_window_frame(pid, crate::fixture::rect_to_array(rect))
                .map_err(|detail| failed(&detail));
        }
    }
    let access = window_platform_access();
    if access == PlatformAccess::Unsupported {
        return Err(AxCallError::Unsupported);
    }
    if pid <= 0 || !geom::finite_rect(rect) || rect.width <= 0.0 || rect.height <= 0.0 {
        return Err(failed("invalid window frame"));
    }
    if access == PlatformAccess::Untrusted {
        return Err(AxCallError::Untrusted);
    }
    crate::platform::assign_window_frame(pid, rect).map_err(|err| clarify(err, "Window move"))
}

pub async fn set_window_frame_async(pid: i32, rect: AxRect) -> Result<(), AxCallError> {
    blocking_within(PLACE_CAP, move || set_window_frame(pid, rect)).await
}

fn planned_frame(
    preset: WindowPreset,
    current: AxRect,
    active: AxRect,
    screens: &[AxRect],
    saved: Option<AxRect>,
) -> Result<(AxRect, AxRect), AxCallError> {
    if preset == WindowPreset::Restore {
        let Some(saved) = saved else {
            return Err(failed("No saved window frame to restore"));
        };
        return Ok((saved, active));
    }
    let target = compute_preset_rect(preset, current, active, screens);
    let bounds = if matches!(
        preset,
        WindowPreset::NextDisplay | WindowPreset::PrevDisplay
    ) {
        geom::screen_containing(target, screens).unwrap_or(active)
    } else {
        active
    };
    Ok((target, bounds))
}

pub(crate) fn commit_layout_memory(pid: i32, preset: WindowPreset, before: AxRect) {
    let mut frames = lock_memory();
    if preset == WindowPreset::Restore {
        frames.remove(&pid);
        return;
    }
    if frames.contains_key(&pid) {
        return;
    }
    if frames.len() >= MAX_SAVED_LAYOUT_FRAMES
        && let Some(&evict_pid) = frames.keys().next()
    {
        frames.remove(&evict_pid);
    }
    frames.insert(pid, before);
}

#[cfg(test)]
pub(crate) fn saved_frame(pid: i32) -> Option<AxRect> {
    lock_memory().get(&pid).copied()
}

fn lock_memory() -> MutexGuard<'static, HashMap<i32, AxRect>> {
    memory().lock().unwrap_or_else(|err| err.into_inner())
}

fn memory() -> &'static Mutex<HashMap<i32, AxRect>> {
    static MEMORY: OnceLock<Mutex<HashMap<i32, AxRect>>> = OnceLock::new();
    MEMORY.get_or_init(|| Mutex::new(HashMap::new()))
}

fn failed(detail: &str) -> AxCallError {
    AxCallError::Failed(ax_error_message(
        &AxCallError::Failed(detail.to_owned()),
        "Window move",
    ))
}
