use std::ffi::c_void;
use std::time::{Duration, Instant};

use spark_plugin_sdk::macos_ax::AxCallError;

use super::cf::{self, AutoreleasePool, CfType};
use super::link::{self, CgPoint, CgSize};
use crate::types::AxRect;

const AX_CGPOINT: u32 = 1;
const AX_CGSIZE: u32 = 2;
const AX_API_DISABLED: i32 = -25211;
const AX_TIMEOUT_SECONDS: f32 = 0.25;
const FRAME_OP_BUDGET: Duration = Duration::from_millis(750);
const MAX_SCANNED_APP_WINDOWS: usize = 32;

/// Reads the frontmost window frame directly on the caller thread (macOS AX IPC is thread-safe).
pub(crate) fn front_window_frame(pid: i32) -> Result<AxRect, AxCallError> {
    read_front(pid)
}

/// Writes the frontmost window frame directly on the caller thread without hopping to main.
pub(crate) fn assign_window_frame(pid: i32, rect: AxRect) -> Result<(), AxCallError> {
    write_front(pid, rect)
}

fn read_front(pid: i32) -> Result<AxRect, AxCallError> {
    let _pool = AutoreleasePool::new();
    ensure_trusted()?;
    let deadline = Instant::now() + FRAME_OP_BUDGET;
    with_window(pid, deadline, |window| {
        if Instant::now() >= deadline {
            return Err(failed("timed out reading window frame"));
        }
        window_frame(window)
    })
}

fn write_front(pid: i32, rect: AxRect) -> Result<(), AxCallError> {
    let _pool = AutoreleasePool::new();
    ensure_trusted()?;
    let deadline = Instant::now() + FRAME_OP_BUDGET;
    with_window(pid, deadline, |window| {
        if Instant::now() >= deadline {
            return Err(failed("timed out moving window"));
        }
        unminimize(window);
        match assign_frame(window, rect, deadline) {
            Set::Untrusted => Err(AxCallError::Untrusted),
            Set::Ok => Ok(()),
            Set::Failed => {
                if Instant::now() < deadline
                    && window_frame(window)
                        .ok()
                        .is_some_and(|after| rects_near(after, rect))
                {
                    Ok(())
                } else {
                    Err(failed("couldn't move the window"))
                }
            }
        }
    })
}

fn with_window<T>(
    pid: i32,
    deadline: Instant,
    body: impl FnOnce(&CfType) -> Result<T, AxCallError>,
) -> Result<T, AxCallError> {
    if pid <= 0 {
        return Err(failed("invalid application"));
    }
    let Some(app) = app_element(pid) else {
        return Err(failed("couldn't reach that application"));
    };
    let window = target_window(&app, deadline)?;
    body(&window)
}

fn ensure_trusted() -> Result<(), AxCallError> {
    if unsafe { link::AXIsProcessTrusted() } == 0 {
        Err(AxCallError::Untrusted)
    } else {
        Ok(())
    }
}

fn app_element(pid: i32) -> Option<CfType> {
    let element = unsafe { link::AXUIElementCreateApplication(pid) };
    let element = CfType::from_owned(element)?;
    let _ = unsafe { link::AXUIElementSetMessagingTimeout(element.as_ptr(), AX_TIMEOUT_SECONDS) };
    Some(element)
}

fn target_window(app: &CfType, deadline: Instant) -> Result<CfType, AxCallError> {
    for name in ["AXFocusedWindow", "AXMain"] {
        if Instant::now() >= deadline {
            return Err(failed("timed out locating window"));
        }
        if let Some(window) = copy_element_attribute(app, name)?
            && !is_minimized(&window)
        {
            return Ok(window);
        }
    }
    if Instant::now() < deadline
        && let Some(list) = copy_attribute(app, "AXWindows")?
        && let Some(window) = window_from_array(&list, deadline)
    {
        return Ok(window);
    }
    for name in ["AXFocusedWindow", "AXMain"] {
        if Instant::now() >= deadline {
            break;
        }
        if let Some(window) = copy_element_attribute(app, name)? {
            return Ok(window);
        }
    }
    Err(failed("couldn't find a window for that application"))
}

fn window_from_array(list: &CfType, deadline: Instant) -> Option<CfType> {
    if !cf::is_type(list.as_ptr().cast_const(), unsafe {
        link::CFArrayGetTypeID()
    }) {
        return None;
    }
    let ax_type = unsafe { link::AXUIElementGetTypeID() };
    let count = cf::array_len(list.as_ptr().cast_const()).min(MAX_SCANNED_APP_WINDOWS);
    let mut minimized = None;
    for index in 0..count {
        if Instant::now() >= deadline {
            break;
        }
        let raw = cf::array_at(list.as_ptr().cast_const(), index);
        if !cf::is_type(raw, ax_type) {
            continue;
        }
        let owned = unsafe { link::CFRetain(raw) };
        let Some(window) = CfType::from_owned(owned.cast_mut()) else {
            continue;
        };
        let _ =
            unsafe { link::AXUIElementSetMessagingTimeout(window.as_ptr(), AX_TIMEOUT_SECONDS) };
        if is_minimized(&window) {
            if minimized.is_none() {
                minimized = Some(window);
            }
            continue;
        }
        return Some(window);
    }
    minimized
}

fn is_minimized(window: &CfType) -> bool {
    copy_attribute(window, "AXMinimized")
        .ok()
        .flatten()
        .is_some_and(|flag| cf::bool_from_cf(flag.as_ptr().cast_const()) == Some(true))
}

fn unminimize(window: &CfType) {
    if !is_minimized(window) {
        return;
    }
    let Some(name) = cf::cf_string("AXMinimized") else {
        return;
    };
    unsafe {
        link::AXUIElementSetAttributeValue(
            window.as_ptr(),
            name.as_ptr().cast_const(),
            link::kCFBooleanFalse,
        );
    }
}

fn window_frame(window: &CfType) -> Result<AxRect, AxCallError> {
    let _ = unsafe { link::AXUIElementSetMessagingTimeout(window.as_ptr(), AX_TIMEOUT_SECONDS) };
    let position = copy_attribute(window, "AXPosition")?
        .ok_or_else(|| failed("couldn't read the window frame"))?;
    let size = copy_attribute(window, "AXSize")?
        .ok_or_else(|| failed("couldn't read the window frame"))?;
    let point = ax_get::<CgPoint>(&position, AX_CGPOINT)
        .ok_or_else(|| failed("couldn't read the window frame"))?;
    let size = ax_get::<CgSize>(&size, AX_CGSIZE)
        .ok_or_else(|| failed("couldn't read the window frame"))?;
    let rect = AxRect {
        x: point.x,
        y: point.y,
        width: size.width,
        height: size.height,
    };
    if rect.width > 0.0 && rect.height > 0.0 && rect.x.is_finite() && rect.y.is_finite() {
        Ok(rect)
    } else {
        Err(failed("couldn't read the window frame"))
    }
}

fn assign_frame(window: &CfType, rect: AxRect, deadline: Instant) -> Set {
    let _ = unsafe { link::AXUIElementSetMessagingTimeout(window.as_ptr(), AX_TIMEOUT_SECONDS) };
    let first = set_size(window, rect.width, rect.height);
    if matches!(first, Set::Untrusted) || Instant::now() >= deadline {
        return first;
    }
    let moved = set_position(window, rect.x, rect.y);
    if matches!(moved, Set::Untrusted) || Instant::now() >= deadline {
        return moved;
    }
    let second = set_size(window, rect.width, rect.height);
    if matches!(second, Set::Untrusted) {
        return second;
    }
    if matches!(moved, Set::Ok) && matches!(second, Set::Ok) {
        Set::Ok
    } else {
        Set::Failed
    }
}

fn set_position(window: &CfType, x: f64, y: f64) -> Set {
    let Some(value) = ax_point_value(x, y) else {
        return Set::Failed;
    };
    set_attribute(window, "AXPosition", &value)
}

fn set_size(window: &CfType, width: f64, height: f64) -> Set {
    let Some(value) = ax_size_value(width, height) else {
        return Set::Failed;
    };
    set_attribute(window, "AXSize", &value)
}

fn set_attribute(window: &CfType, name: &str, value: &CfType) -> Set {
    let Some(attribute) = cf::cf_string(name) else {
        return Set::Failed;
    };
    let err = unsafe {
        link::AXUIElementSetAttributeValue(
            window.as_ptr(),
            attribute.as_ptr().cast_const(),
            value.as_ptr().cast_const(),
        )
    };
    interpret(err)
}

fn copy_element_attribute(element: &CfType, name: &str) -> Result<Option<CfType>, AxCallError> {
    let Some(val) = copy_attribute(element, name)? else {
        return Ok(None);
    };
    if !cf::is_type(val.as_ptr().cast_const(), unsafe {
        link::AXUIElementGetTypeID()
    }) {
        return Ok(None);
    }
    let _ = unsafe { link::AXUIElementSetMessagingTimeout(val.as_ptr(), AX_TIMEOUT_SECONDS) };
    Ok(Some(val))
}

fn copy_attribute(element: &CfType, name: &str) -> Result<Option<CfType>, AxCallError> {
    let Some(attribute) = cf::cf_string(name) else {
        return Ok(None);
    };
    let mut value: *const c_void = std::ptr::null();
    let err = unsafe {
        link::AXUIElementCopyAttributeValue(
            element.as_ptr(),
            attribute.as_ptr().cast_const(),
            &raw mut value,
        )
    };
    if err != 0 || value.is_null() {
        if !value.is_null() {
            unsafe { link::CFRelease(value) };
        }
        if err == AX_API_DISABLED {
            return Err(AxCallError::Untrusted);
        }
        return Ok(None);
    }
    Ok(CfType::from_owned(value.cast_mut()))
}

fn interpret(err: i32) -> Set {
    if err == 0 {
        Set::Ok
    } else if err == AX_API_DISABLED {
        Set::Untrusted
    } else {
        Set::Failed
    }
}

fn ax_get<T: Copy>(value: &CfType, kind: u32) -> Option<T> {
    if !is_ax_value(value.as_ptr()) || unsafe { link::AXValueGetType(value.as_ptr()) } != kind {
        return None;
    }
    unsafe {
        let mut out = std::mem::zeroed::<T>();
        let ok = link::AXValueGetValue(value.as_ptr(), kind, (&raw mut out).cast());
        if ok == 0 { None } else { Some(out) }
    }
}

fn is_ax_value(value: *mut c_void) -> bool {
    !value.is_null() && unsafe { link::CFGetTypeID(value.cast_const()) == link::AXValueGetTypeID() }
}

fn ax_point_value(x: f64, y: f64) -> Option<CfType> {
    let point = CgPoint { x, y };
    ax_create(AX_CGPOINT, (&raw const point).cast())
}

fn ax_size_value(width: f64, height: f64) -> Option<CfType> {
    let size = CgSize { width, height };
    ax_create(AX_CGSIZE, (&raw const size).cast())
}

fn ax_create(kind: u32, value: *const c_void) -> Option<CfType> {
    CfType::from_owned(unsafe { link::AXValueCreate(kind, value) })
}

fn rects_near(left: AxRect, right: AxRect) -> bool {
    (left.x - right.x).abs() <= 8.0
        && (left.y - right.y).abs() <= 8.0
        && (left.width - right.width).abs() <= 8.0
        && (left.height - right.height).abs() <= 8.0
}

fn failed(detail: &str) -> AxCallError {
    AxCallError::Failed(detail.to_owned())
}

enum Set {
    Ok,
    Untrusted,
    Failed,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ax_frame_calls_execute_directly_on_background_thread() {
        let worker = std::thread::spawn(|| {
            assert!(
                !super::super::is_main_thread(),
                "spawned worker must not be the main thread"
            );
            let read = front_window_frame(-1);
            assert!(matches!(
                read,
                Err(AxCallError::Untrusted | AxCallError::Failed(_))
            ));
            let rect = AxRect {
                x: 0.0,
                y: 0.0,
                width: 400.0,
                height: 300.0,
            };
            let write = assign_window_frame(-1, rect);
            assert!(matches!(
                write,
                Err(AxCallError::Untrusted | AxCallError::Failed(_))
            ));
        });
        worker.join().expect("ax background worker panicked");
    }
}
